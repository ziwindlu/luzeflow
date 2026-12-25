mod client;
mod datagram;
mod network;
mod relay;
mod resident;

use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::{UdpSocket, UnixListener};
use tokio::signal::unix::{signal, SignalKind};

use super::{dhcp, Interface, Settings, SOCKET};
use crate::state::write_private;
use network::{run, Inventory, ANCHOR, IFCONFIG, PFCTL, SYSCTL};

const DIRECTORY: &str = "/Library/Application Support/Luzeflow Gateway";
const FORWARDING: &str = "net.inet.ip.forwarding";
const QUARANTINE: &str = "block drop in quick on";

pub(super) async fn interfaces() -> Result<Vec<Interface>, String> {
    Ok(Inventory::read().await?.interfaces)
}

pub(super) async fn run_helper() -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("网关助手需要管理员安装。".into());
    }
    let directory = Path::new(DIRECTORY);
    let _lock = lock_helper(directory)?;
    let journal = directory.join("gateway.json");
    let mut terminate = signal(SignalKind::terminate()).map_err(|error| error.to_string())?;
    let mut args = std::env::args().skip(1);
    let (Some(mode), None) = (args.next(), args.next()) else {
        return Err("网关助手需要由 launchd 以已授权用户的 UID 启动。".into());
    };
    if mode == "--recover" {
        return restore(&journal).await;
    }
    let uid: u32 = mode
        .parse()
        .ok()
        .filter(|uid| *uid > 0)
        .ok_or("网关助手的用户 UID 无效。")?;
    if let Err(error) = restore(&journal).await {
        eprintln!("网关恢复待重试：{error}");
    }
    let clients = client::Clients::load(directory, uid)?;
    let socket = GatewaySocket::open(uid)?;

    resident::serve(uid, &clients, &socket.0, &journal, &mut terminate).await
}

fn lock_helper(directory: &Path) -> Result<File, String> {
    let metadata = fs::symlink_metadata(directory).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err("网关助手安装目录需要由管理员独占管理。".into());
    }
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("gateway.lock"))
        .map_err(|error| error.to_string())?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("网关助手已经在运行。".into());
    }
    Ok(lock)
}

struct GatewaySocket(UnixListener);

impl GatewaySocket {
    fn open(uid: u32) -> Result<Self, String> {
        let path = Path::new(SOCKET);
        if let Ok(metadata) = fs::symlink_metadata(path) {
            if !metadata.file_type().is_socket() {
                return Err("网关助手的 socket 路径已被占用。".into());
            }
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
        let socket = Self(UnixListener::bind(path).map_err(|error| error.to_string())?);
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
        let c_path = CString::new(SOCKET).map_err(|error| error.to_string())?;
        if unsafe { libc::chown(c_path.as_ptr(), uid, u32::MAX) } != 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(socket)
    }
}

impl Drop for GatewaySocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(SOCKET);
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    #[serde(default = "legacy_gateway")]
    gateway: Ipv4Addr,
    boot: String,
    interface: String,
    mac: String,
    was_up: bool,
    vlan: Option<Vlan>,
    token: Option<u64>,
    filter: bool,
    forwarding: bool,
    addressing: bool,
    #[serde(default)]
    redirect: bool,
    egress: String,
    served: bool,
    pf_references: Vec<u64>,
}

#[derive(Serialize, Deserialize)]
struct Vlan {
    parent: String,
    tag: u16,
    index: Option<u32>,
}

fn legacy_gateway() -> Ipv4Addr {
    Settings::default().address(1)
}

impl Journal {
    fn save(&self, path: &Path) -> Result<(), String> {
        let data = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        write_private(path, &data).map_err(|_| "无法保存网关恢复记录。".into())
    }
}

async fn boot_id() -> Result<String, String> {
    Ok(run(SYSCTL, &["-n", "kern.bootsessionuuid"], None)
        .await?
        .trim()
        .to_owned())
}

async fn restore(path: &Path) -> Result<(), String> {
    let mut journal = match fs::read(path) {
        Ok(data) => {
            serde_json::from_slice::<Journal>(&data).map_err(|_| "网关恢复记录无法读取。")?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    if boot_id().await? == journal.boot {
        if journal.forwarding {
            let current = pf_references().await?;
            if current
                .iter()
                .all(|token| journal.pf_references.contains(token) || Some(*token) == journal.token)
                && run(SYSCTL, &["-n", FORWARDING], None).await?.trim() == "1"
            {
                run(SYSCTL, &["-w", "net.inet.ip.forwarding=0"], None).await?;
            }
            journal.forwarding = false;
            journal.save(path)?;
        }
        if let Some(link) = network::get_links().await?.get(&journal.interface) {
            if let Some(vlan) = &journal.vlan {
                if vlan
                    .index
                    .is_some_and(|owned| interface_index(&journal.interface).ok() == Some(owned))
                    && (link.is_vlan(&vlan.parent, vlan.tag) || link.unconfigured_vlan())
                {
                    run(IFCONFIG, &[&journal.interface, "destroy"], None).await?;
                }
            } else if journal.addressing && link.mac() == Some(journal.mac.as_str()) {
                if link.has_gateway(journal.gateway) {
                    run(
                        IFCONFIG,
                        &[
                            &journal.interface,
                            "inet",
                            &journal.gateway.to_string(),
                            "-alias",
                        ],
                        None,
                    )
                    .await?;
                }
                if !journal.was_up
                    && network::get_links()
                        .await?
                        .get(&journal.interface)
                        .is_some_and(|link| link.unnumbered())
                {
                    run(IFCONFIG, &[&journal.interface, "down"], None).await?;
                }
            }
        }
        if journal.filter {
            let subnet = format!(
                "{}/24",
                Ipv4Addr::from(u32::from(journal.gateway) & (u32::MAX << 8))
            );
            if journal.served && journal.redirect && interface_index(&journal.interface).is_ok() {
                run(PFCTL, &["-i", &journal.interface, "-k", &subnet], None).await?;
            }
            if journal.served && interface_index(&journal.egress).is_ok() {
                run(PFCTL, &["-i", &journal.egress, "-k", &subnet], None).await?;
            }
            network::load_pf("").await?;
            journal.filter = false;
            journal.save(path)?;
        }
        if let Some(token) = journal.token {
            if pf_references().await?.contains(&token) {
                run(PFCTL, &["-X", &token.to_string()], None).await?;
            }
        }
    }
    fs::remove_file(path).map_err(|_| "无法删除网关恢复记录。".into())
}

async fn pf_references() -> Result<Vec<u64>, String> {
    let output = run(PFCTL, &["-s", "References"], None).await?;
    parse_references(&output)
}

fn parse_references(output: &str) -> Result<Vec<u64>, String> {
    let mut tokens = Vec::new();
    for line in output.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields
            .first()
            .and_then(|pid| pid.parse::<u32>().ok())
            .is_some()
        {
            let days = fields
                .iter()
                .rposition(|field| matches!(*field, "day" | "days"))
                .unwrap_or(fields.len());
            let token = days
                .checked_sub(2)
                .and_then(|index| fields.get(index))
                .and_then(|field| field.parse().ok())
                .ok_or("无法确认 PF 的会话引用。")?;
            tokens.push(token);
        }
    }
    Ok(tokens)
}

async fn enable(
    settings: Settings,
    path: &Path,
    expected_mac: Option<&str>,
) -> Result<Active, String> {
    if !settings.enabled {
        return Err("未请求启用网关。".into());
    }
    settings.validate()?;
    restore(path).await?;
    let (inventory, boot, _, previous_forwarding, references) = tokio::try_join!(
        Inventory::read(),
        boot_id(),
        network::check_pf_anchors(settings.lan.as_ref().is_some_and(super::Lan::redirect)),
        run(SYSCTL, &["-n", FORWARDING], None),
        pf_references(),
    )?;
    inventory.preflight(&settings)?;
    if let Some(lan) = &settings.lan {
        relay::check_services(lan).await?;
    }
    let link = inventory
        .links
        .get(&settings.interface_name)
        .ok_or("未找到所选网络接口。")?;
    if expected_mac.is_some() && expected_mac != link.mac() {
        return Err("网关入口硬件地址已变化，请重新选择网卡。".into());
    }
    let reuse = settings.interface_name == "bridge0" && link.has_gateway(settings.address(1));
    network::check_subnet_route(&settings, reuse).await?;
    let iface = if settings.vlan_id.is_some() {
        inventory.free_vlan()?
    } else {
        settings.interface_name.clone()
    };
    let egress = network::egress(&settings, &iface).await?;
    let mut journal = Journal {
        gateway: settings.address(1),
        boot,
        interface: iface,
        mac: link.mac().ok_or("无法识别所选网络接口。")?.into(),
        was_up: link.up(),
        vlan: settings.vlan_id.map(|tag| Vlan {
            tag,
            parent: settings.interface_name.clone(),
            index: None,
        }),
        token: None,
        filter: false,
        forwarding: false,
        addressing: false,
        redirect: settings.lan.as_ref().is_some_and(super::Lan::redirect),
        egress: egress.interface.clone(),
        served: false,
        pf_references: references,
    };
    journal.save(path)?;
    match apply(
        &settings,
        egress,
        previous_forwarding.trim(),
        &mut journal,
        path,
    )
    .await
    {
        Ok(active) => Ok(active),
        Err(error) => match restore(path).await {
            Ok(()) => Err(error),
            Err(recovery) => Err(format!("{error} 网关恢复遇到错误：{recovery}")),
        },
    }
}

async fn apply(
    settings: &Settings,
    egress: network::Route,
    previous_forwarding: &str,
    journal: &mut Journal,
    path: &Path,
) -> Result<Active, String> {
    if !["0", "1"].contains(&previous_forwarding) {
        return Err("无法确定系统 IPv4 转发状态。".into());
    }
    let interface = journal.interface.clone();
    if let Some(vlan) = &mut journal.vlan {
        let parent = vlan.parent.clone();
        let tag = vlan.tag;
        run(IFCONFIG, &[&interface, "create"], None).await?;
        vlan.index = Some(interface_index(&interface)?);
        if let Err(error) = journal.save(path) {
            run(IFCONFIG, &[&interface, "destroy"], None).await?;
            return Err(error);
        }
        run(
            IFCONFIG,
            &[&interface, "vlan", &tag.to_string(), "vlandev", &parent],
            None,
        )
        .await?;
        if !network::get_links()
            .await?
            .get(&interface)
            .is_some_and(|link| link.is_vlan(&parent, tag))
        {
            return Err("未能确认 VLAN 已配置。".into());
        }
    }

    let token = run(PFCTL, &["-E"], None)
        .await?
        .lines()
        .find_map(|line| {
            let (label, value) = line.split_once(':')?;
            (label.trim() == "Token")
                .then(|| value.trim().parse::<u64>().ok())
                .flatten()
        })
        .ok_or("无法取得 PF 网关的会话授权。")?;
    journal.token = Some(token);
    if let Err(error) = journal.save(path) {
        let _ = run(PFCTL, &["-X", &token.to_string()], None).await;
        return Err(error);
    }
    journal.filter = true;
    journal.save(path)?;
    network::load_pf(&format!("{QUARANTINE} {interface} all\n")).await?;

    if !network::get_links()
        .await?
        .get(&interface)
        .is_some_and(|link| link.has_gateway(journal.gateway))
    {
        journal.addressing = true;
        journal.save(path)?;
        run(
            IFCONFIG,
            &[
                &interface,
                "inet",
                &format!("{}/24", journal.gateway),
                "alias",
                "up",
            ],
            None,
        )
        .await?;
    }
    if network::route(&settings.address(2).to_string())
        .await?
        .interface
        != interface
    {
        return Err(
            "系统没有将网关子网路由到所选网卡。若在用 Tailscale 出口，请允许访问本地网络。".into(),
        );
    }
    let ingress_index = interface_index(&interface)?;
    let egress_index = interface_index(&egress.interface)?;
    let dhcp = bind_dhcp(ingress_index).map_err(|error| {
        eprintln!("gateway DHCP bind: {error}");
        "无法在入口启动 DHCP。请检查是否已有 DHCP 服务占用 UDP 67。"
    })?;
    let dhcp_server = dhcp::Server::with_lan(
        settings.dns_server,
        lease_path(path, settings, &journal.mac)?,
        journal.gateway,
        settings.lan.clone().unwrap_or_default(),
    )
    .map_err(|_| "无法读取网关 DHCP 租约。")?;
    let relay = relay::Relay::start(settings, ingress_index).await?;
    network::load_pf(&network::rules(
        &interface,
        &egress.interface,
        previous_forwarding == "0",
        settings,
        relay.as_ref().map(relay::Relay::port),
    ))
    .await?;

    if previous_forwarding == "0" {
        journal.forwarding = true;
        journal.save(path)?;
        run(SYSCTL, &["-w", "net.inet.ip.forwarding=1"], None).await?;
    }
    let active = Active {
        mac: journal.mac.clone(),
        settings: settings.clone(),
        interface,
        ingress_index,
        egress,
        egress_index,
        dhcp,
        dhcp_server,
        relay,
    };
    active.healthy().await?;
    journal.served = true;
    journal.save(path)?;
    Ok(active)
}

fn lease_path(journal: &Path, settings: &Settings, mac: &str) -> Result<PathBuf, String> {
    let directory = journal.with_file_name("leases");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let network_id = mac.replace(':', "");
    if network_id.len() != 12 || !network_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("网关网卡硬件地址无效。".into());
    }
    let suffix = if settings.subnet == luzeflow_core::gateway::DEFAULT_SUBNET {
        String::new()
    } else {
        format!("-{}", settings.address(0))
    };
    Ok(directory.join(format!(
        "{}-{network_id}-{}{suffix}.json",
        settings.interface_name,
        settings.vlan_id.unwrap_or(0)
    )))
}

struct Active {
    mac: String,
    settings: Settings,
    interface: String,
    ingress_index: u32,
    egress: network::Route,
    egress_index: u32,
    dhcp: UdpSocket,
    dhcp_server: dhcp::Server,
    relay: Option<relay::Relay>,
}

impl Active {
    async fn healthy(&self) -> Result<(), String> {
        if interface_index(&self.interface)? != self.ingress_index
            || interface_index(&self.egress.interface)? != self.egress_index
        {
            return Err("网关或上游网卡已变化。".into());
        }
        let probe = self.settings.address(2).to_string();
        let (egress, ingress, forwarding, pf, installed, nat, _) = tokio::try_join!(
            network::egress(&self.settings, &self.interface),
            network::route(&probe),
            run(SYSCTL, &["-n", FORWARDING], None),
            run(PFCTL, &["-s", "info"], None),
            run(PFCTL, &["-a", ANCHOR, "-s", "rules"], None),
            run(PFCTL, &["-a", ANCHOR, "-s", "nat"], None),
            network::check_pf_anchors(self.settings.lan.as_ref().is_some_and(super::Lan::redirect)),
        )?;
        if egress.interface != self.egress.interface
            || egress.gateway != self.egress.gateway
            || ingress.interface != self.interface
        {
            return Err("IPv4 出口或网关路由已变化。".into());
        }
        if let Some(lan) = &self.settings.lan {
            let links = network::get_links().await?;
            if !links
                .get(&self.interface)
                .is_some_and(|link| link.has_gateway(self.settings.address(1)))
                || links
                    .get(&self.settings.interface_name)
                    .and_then(|link| link.mac())
                    != Some(self.mac.as_str())
            {
                return Err("网关入口地址或硬件发生变化。".into());
            }
            if lan.redirect() && self.relay.is_none() {
                return Err("本机分流服务未启动。".into());
            }
        }
        if let Some(relay) = &self.relay {
            if relay.stopped()
                || !nat.lines().any(|line| {
                    line.starts_with("rdr ") && line.contains(&relay.port().to_string())
                })
            {
                return Err("网关 userspace 转发已停止。".into());
            }
        }
        if forwarding.trim() != "1"
            || !pf.lines().any(|line| line.starts_with("Status: Enabled"))
            || !installed.contains("LUZEFLOW_GW")
            || !nat
                .lines()
                .any(|line| line.starts_with("nat ") && line.contains("LUZEFLOW_GW"))
        {
            return Err("网关的 IPv4 转发或 PF 规则已停用。".into());
        }
        Ok(())
    }

    async fn monitor(mut self) -> String {
        let mut buffer = [0; 4096];
        let mut health = tokio::time::interval(Duration::from_secs(3));
        health.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = health.tick() => {
                    if let Err(error) = self.healthy().await {
                        return error;
                    }
                }
                packet = datagram::receive(&self.dhcp, &mut buffer, self.ingress_index) => {
                    match packet {
                        Ok(Some((length, source))) if source.port() == 68 => {
                            let reply = self.dhcp_server.handle_durable(&buffer[..length], *source.ip(), Instant::now());
                            let Ok(reply) = reply else { return "无法保存 DHCP 租约，网关已停止。".into() };
                            if let Some(response) = reply {
                                let target = SocketAddrV4::new(response.to, 68);
                                let _ = tokio::time::timeout(Duration::from_secs(1),
                                    datagram::send(&self.dhcp, &response.bytes, self.settings.address(1), target)).await;
                            }
                        }
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("gateway DHCP receive: {error}");
                            return "网关入口的 DHCP 已停止。".into();
                        }
                    }
                }
            }
        }
    }
}

fn interface_index(name: &str) -> Result<u32, String> {
    let name = CString::new(name).map_err(|error| error.to_string())?;
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    if index == 0 {
        return Err("未找到所选网卡或出口。".into());
    }
    Ok(index)
}

fn bind_dhcp(index: u32) -> io::Result<UdpSocket> {
    let fd = socket_result(unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) })?;
    let socket = unsafe { std::net::UdpSocket::from_raw_fd(fd) };
    socket_result(unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) })?;
    bind_interface(fd, index)?;
    datagram::receive_interface(fd)?;
    socket.set_broadcast(true)?;
    socket.set_nonblocking(true)?;
    let address = libc::sockaddr_in {
        sin_len: std::mem::size_of::<libc::sockaddr_in>() as u8,
        sin_family: libc::AF_INET as u8,
        sin_port: 67_u16.to_be(),
        sin_addr: libc::in_addr {
            s_addr: u32::from(Ipv4Addr::UNSPECIFIED),
        },
        sin_zero: [0; 8],
    };
    socket_result(unsafe {
        libc::bind(
            fd,
            std::ptr::from_ref(&address).cast(),
            u32::from(address.sin_len),
        )
    })?;
    UdpSocket::from_std(socket)
}

fn bind_interface(fd: RawFd, index: u32) -> io::Result<()> {
    socket_result(unsafe {
        libc::setsockopt(
            fd,
            libc::IPPROTO_IP,
            libc::IP_BOUND_IF,
            std::ptr::from_ref(&index).cast(),
            std::mem::size_of_val(&index) as libc::socklen_t,
        )
    })
    .map(|_| ())
}

fn socket_result(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shared_pf_reference_tokens_without_process_name_assumptions() {
        let tokens = parse_references("TOKENS:\nPID  Process Name   TOKEN     TIMESTAMP\n12  pfctl  987654321  0 days 00:01:23\n14  sharing service 12345678  1 days 01:02:04\n").unwrap();
        assert_eq!(tokens, [987654321, 12345678]);
        assert!(parse_references("No pf_enabled references")
            .unwrap()
            .is_empty());
        assert!(parse_references("12 pfctl malformed output").is_err());
    }
}
