//! Transparent LAN ingress. Only the authenticated gateway helper can query PF.
//! All upstream sockets connect to local, user-managed services.
mod socks;
#[cfg(test)]
mod tests;

use super::super::{Lan, Settings};
use std::{
    collections::HashMap,
    fs::File,
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    os::fd::AsRawFd,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::mpsc,
    task::JoinSet,
    time::timeout,
};

const HANDSHAKE: Duration = Duration::from_secs(5);
const MAX_SESSIONS: usize = 1024;
const MAX_DATAGRAM: usize = 65535;

pub(super) async fn check_services(lan: &Lan) -> Result<(), String> {
    let ports = [lan.tailnet_port, lan.public_port];
    for port in ports
        .into_iter()
        .flatten()
        .collect::<std::collections::BTreeSet<_>>()
    {
        if !matches!(
            timeout(Duration::from_secs(2), socks::handshake(port)).await,
            Ok(Ok(_))
        ) {
            return Err(format!("127.0.0.1:{port} 未提供可用的免认证 SOCKS5 服务。"));
        }
    }
    if let Some(port) = lan.dns_port {
        if !matches!(
            timeout(
                Duration::from_secs(2),
                TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            )
            .await,
            Ok(Ok(_))
        ) {
            return Err(format!(
                "本机 DNS 未监听 127.0.0.1:{port}，请检查 DNS 设置。"
            ));
        }
    }
    Ok(())
}

// XNU bsd/net/pfvar.h: pfioc_natlook uses four 16-byte pf_addr and
// four 4-byte pf_state_xport unions followed by four single-byte fields.
#[repr(C)]
#[derive(Default)]
struct NatLookup {
    addresses: [[u8; 16]; 4],
    ports: [[u8; 4]; 4],
    family: u8,
    protocol: u8,
    variant: u8,
    direction: u8,
}

fn destination(
    pf: &File,
    source: SocketAddr,
    local: SocketAddrV4,
    protocol: i32,
) -> io::Result<SocketAddrV4> {
    const DIOCNATLOOK: libc::c_ulong = 0xc0544417;
    const _: () = assert!(std::mem::size_of::<NatLookup>() == 84);
    let SocketAddr::V4(source) = source else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    if source.ip().octets()[..3] != local.ip().octets()[..3]
        || !(2..=254).contains(&source.ip().octets()[3])
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut lookup = NatLookup {
        family: libc::AF_INET as u8,
        protocol: protocol as u8,
        direction: 2,
        ..Default::default()
    };
    for (i, addr) in [source, local].iter().enumerate() {
        lookup.addresses[i][..4].copy_from_slice(&addr.ip().octets());
        lookup.ports[i][..2].copy_from_slice(&addr.port().to_be_bytes());
    }
    // SAFETY: this Darwin ioctl reads and writes exactly one pfioc_natlook.
    if unsafe { libc::ioctl(pf.as_raw_fd(), DIOCNATLOOK, &mut lookup) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let [a, b, c, d, ..] = lookup.addresses[3];
    let [hi, lo, ..] = lookup.ports[3];
    Ok(SocketAddrV4::new(
        Ipv4Addr::new(a, b, c, d),
        u16::from_be_bytes([hi, lo]),
    ))
}

#[derive(Clone, Copy)]
enum Service {
    Dns(u16),
    Socks(u16),
}

fn service(lan: &Lan, gateway: Ipv4Addr, target: SocketAddrV4) -> Option<Service> {
    let ip = *target.ip();
    if ip == gateway && target.port() == 53 {
        return lan.dns_port.map(Service::Dns);
    }
    let [first, second, ..] = ip.octets();
    if first == 100 && (64..=127).contains(&second) {
        return lan.tailnet_port.map(Service::Socks);
    }
    if first == 0 || first >= 224 || ip.is_loopback() || ip.is_private() || ip.is_link_local() {
        return None;
    }
    lan.public_port.map(Service::Socks)
}

pub(super) struct Relay {
    port: u16,
    worker: tokio::task::JoinHandle<io::Result<()>>,
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
impl Relay {
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn stopped(&self) -> bool {
        self.worker.is_finished()
    }
    pub async fn start(settings: &Settings, index: u32) -> Result<Option<Self>, String> {
        let Some(lan) = settings.lan.as_ref().filter(|lan| lan.redirect()).cloned() else {
            return Ok(None);
        };
        let gateway = settings.address(1);
        let pf = File::open("/dev/pf").map_err(|_| "无法读取 pf 转发状态。")?;
        let tcp = TcpListener::bind((gateway, 0))
            .await
            .map_err(|_| "无法绑定网关 TCP 转发端口。")?;
        let port = tcp.local_addr().map_err(|e| e.to_string())?.port();
        let local = SocketAddrV4::new(gateway, port);
        let udp = UdpSocket::bind(local)
            .await
            .map_err(|_| "无法绑定网关 UDP 转发端口。")?;
        for fd in [tcp.as_raw_fd(), udp.as_raw_fd()] {
            super::bind_interface(fd, index).map_err(|_| "无法将转发服务限制在所选网卡。")?;
        }
        let worker = tokio::spawn(serve(lan, local, pf, tcp, Arc::new(udp)));
        Ok(Some(Self { port, worker }))
    }
}

async fn serve(
    lan: Lan,
    local: SocketAddrV4,
    pf: File,
    tcp: TcpListener,
    udp: Arc<UdpSocket>,
) -> io::Result<()> {
    let mut sessions = JoinSet::new();
    let mut flows = HashMap::<(SocketAddr, SocketAddrV4), mpsc::Sender<Vec<u8>>>::new();
    let mut packet = vec![0; MAX_DATAGRAM];
    loop {
        tokio::select! {
            Some(_) = sessions.join_next(), if !sessions.is_empty() => {
                flows.retain(|_, tx| !tx.is_closed());
            }
            accepted = tcp.accept(), if sessions.len() < MAX_SESSIONS => {
                let (stream, source) = accepted?;
                let Ok(target) = destination(&pf, source, local, libc::IPPROTO_TCP) else { continue };
                if let Some(upstream) = service(&lan, *local.ip(), target) {
                    sessions.spawn(relay_tcp(stream, target, upstream));
                }
            }
            received = udp.recv_from(&mut packet) => {
                let (size, source) = received?;
                let Ok(target) = destination(&pf, source, local, libc::IPPROTO_UDP) else { continue };
                let Some(upstream) = service(&lan, *local.ip(), target) else { continue };
                if let Some(tx) = flows.get(&(source, target)).filter(|tx| !tx.is_closed()) {
                    let _ = tx.try_send(packet[..size].to_vec());
                    continue;
                }
                if sessions.len() >= MAX_SESSIONS { continue }
                let (tx, rx) = mpsc::channel(8);
                let _ = tx.try_send(packet[..size].to_vec());
                flows.insert((source, target), tx);
                sessions.spawn(relay_udp(udp.clone(), source, target, upstream, rx));
            }
        }
    }
}

fn valid_query(data: &[u8]) -> bool {
    data.len() >= 12 && data[2] & 0xf8 == 0 && data[4..6] == [0, 1]
}

async fn relay_tcp(
    mut client: TcpStream,
    target: SocketAddrV4,
    upstream: Service,
) -> io::Result<()> {
    match upstream {
        Service::Socks(port) => {
            let (mut proxy, _) = timeout(HANDSHAKE, socks::open(port, Some(target))).await??;
            tokio::io::copy_bidirectional(&mut client, &mut proxy).await?;
        }
        Service::Dns(port) => {
            timeout(Duration::from_secs(30), async {
                let mut server = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
                let mut data = vec![0; MAX_DATAGRAM];
                loop {
                    let len = client.read_u16().await?;
                    let query = &mut data[..usize::from(len)];
                    client.read_exact(query).await?;
                    if !valid_query(query) {
                        return Err::<(), _>(io::Error::from(io::ErrorKind::InvalidData));
                    }
                    server.write_u16(len).await?;
                    server.write_all(query).await?;
                    let size = server.read_u16().await?;
                    let reply = &mut data[..usize::from(size)];
                    server.read_exact(reply).await?;
                    if reply.len() < 12 || reply[2] & 128 == 0 {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    client.write_u16(size).await?;
                    client.write_all(reply).await?;
                }
            })
            .await??;
        }
    }
    Ok(())
}

async fn relay_udp(
    listener: Arc<UdpSocket>,
    source: SocketAddr,
    target: SocketAddrV4,
    upstream: Service,
    mut rx: mpsc::Receiver<Vec<u8>>,
) -> io::Result<()> {
    let (_control, port, header) = match upstream {
        Service::Socks(port) => {
            let (control, relay) = timeout(HANDSHAKE, socks::open(port, None)).await??;
            (Some(control), relay, socks::udp_header(target).to_vec())
        }
        Service::Dns(port) => (None, port, Vec::new()),
    };
    let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    server.connect((Ipv4Addr::LOCALHOST, port)).await?;
    let mut response = vec![0; MAX_DATAGRAM];
    loop {
        tokio::select! {
            Some(data) = rx.recv() => {
                if header.is_empty() && !valid_query(&data) { continue }
                server.send(&[header.as_slice(),&data].concat()).await?;
            }
            size = server.recv(&mut response) => {
                let reply = &response[..size?];
                if header.is_empty() && (reply.len() < 12 || reply[2] & 128 == 0) { continue }
                if let Some(body) = reply.strip_prefix(header.as_slice()) {
                    listener.send_to(body, source).await?;
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(60)) => return Ok(()),
        }
    }
}
