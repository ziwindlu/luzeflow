use super::*;
use tokio::process::Command;

const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;

#[test]
fn selects_only_the_requested_destination_classes() {
    let lan = Lan {
        dns_port: Some(1053),
        tailnet_port: Some(1080),
        public_port: Some(7890),
        ..Default::default()
    };
    let select = |s: &str| service(&lan, Ipv4Addr::new(192, 168, 2, 1), s.parse().unwrap());
    assert!(matches!(
        select("100.90.10.20:22"),
        Some(Service::Socks(1080))
    ));
    assert!(matches!(
        select("198.18.1.1:443"),
        Some(Service::Socks(7890))
    ));
    assert!(matches!(select("192.168.2.1:53"), Some(Service::Dns(1053))));
    for ip in [
        "192.168.2.1:22",
        "127.0.0.1:53",
        "10.2.255.2:53",
        "172.16.0.1:80",
        "224.0.0.1:123",
    ] {
        assert!(select(ip).is_none())
    }
}

async fn tcp_pair(
    target: SocketAddrV4,
    service: Service,
) -> (TcpStream, tokio::task::JoinHandle<io::Result<()>>) {
    let listener = TcpListener::bind((LOOPBACK, 0)).await.unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (connection, _) = listener.accept().await.unwrap();
    (client, tokio::spawn(relay_tcp(connection, target, service)))
}

async fn udp_exchange(target: SocketAddrV4, service: Service, data: &[u8]) -> Vec<u8> {
    let listener = Arc::new(UdpSocket::bind((LOOPBACK, 0)).await.unwrap());
    let client = UdpSocket::bind((LOOPBACK, 0)).await.unwrap();
    let (tx, rx) = mpsc::channel(1);
    let mut worker = tokio::spawn(relay_udp(
        listener,
        client.local_addr().unwrap(),
        target,
        service,
        rx,
    ));
    tx.send(data.to_vec()).await.unwrap();
    let mut buffer = vec![0; 4096];
    let size = tokio::select! {
        result = client.recv(&mut buffer) => result.unwrap(),
        result = &mut worker => panic!("relay exited: {result:?}"),
    };
    worker.abort();
    buffer.truncate(size);
    buffer
}

#[tokio::test]
#[ignore = "requires official macOS sidecar from make test-managed-routing"]
async fn official_core_relays_loopback_tcp_udp_and_dns() {
    timeout(Duration::from_secs(12), run_official_core())
        .await
        .expect("local core relay timed out");
}

async fn run_official_core() {
    let temp = tempfile::tempdir().unwrap();
    let first = TcpListener::bind((LOOPBACK, 0)).await.unwrap();
    let second = TcpListener::bind((LOOPBACK, 0)).await.unwrap();
    let mixed = first.local_addr().unwrap().port();
    let dns = second.local_addr().unwrap().port();
    let config = format!(
        r#"mixed-port: {mixed}
mode: direct
allow-lan: false
ipv6: false
tun: {{enable: false}}
dns:
  enable: true
  listen: 127.0.0.1:{dns}
  enhanced-mode: fake-ip
  nameserver: [127.0.0.1:1]
"#
    );
    std::fs::write(temp.path().join("config.yaml"), config).unwrap();
    drop((first, second));
    let mut core = Command::new(std::env::var_os("LUZEFLOW_TEST_KERNEL").unwrap())
        .arg("-d")
        .arg(temp.path())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let lan = Lan {
        tailnet_port: Some(mixed),
        public_port: Some(mixed),
        dns_port: Some(dns),
        ..Default::default()
    };
    // Wait for both protocols, not just for the TCP listeners to be allocated.
    loop {
        assert!(core.try_wait().unwrap().is_none());
        tokio::time::sleep(Duration::from_millis(50)).await;
        if check_services(&lan).await.is_ok() && socks::open(mixed, None).await.is_ok() {
            break;
        }
    }
    eprintln!("SOCKS5 and DNS ready");
    let origin = TcpListener::bind((LOOPBACK, 0)).await.unwrap();
    let target = SocketAddrV4::new(LOOPBACK, origin.local_addr().unwrap().port());
    let (mut client, worker) = tcp_pair(target, Service::Socks(mixed)).await;
    client.write_all(b"ping").await.unwrap();
    let (mut socket, _) = tokio::select! {
        result = origin.accept() => result.unwrap(),
        result = worker => panic!("SOCKS relay ended before origin accepted: {result:?}"),
    };
    let mut buf = [0; 4];
    socket.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"ping");
    socket.write_all(b"pong").await.unwrap();
    client.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"pong");
    eprintln!("TCP  ping -> pong");
    let udp = UdpSocket::bind((LOOPBACK, 0)).await.unwrap();
    let target = SocketAddrV4::new(LOOPBACK, udp.local_addr().unwrap().port());
    tokio::spawn(async move {
        let mut data = [0; 32];
        let (len, source) = udp.recv_from(&mut data).await.unwrap();
        udp.send_to(&data[..len], source).await.unwrap();
    });
    assert_eq!(
        udp_exchange(target, Service::Socks(mixed), b"lan-udp").await,
        b"lan-udp"
    );
    eprintln!("UDP  lan-udp -> lan-udp");
    let query = b"\x12\x34\x01\0\0\x01\0\0\0\0\0\0\x07gateway\x04test\0\0\x01\0\x01";
    let resolver = SocketAddrV4::new(LOOPBACK, 53);
    let datagram = udp_exchange(resolver, Service::Dns(dns), query).await;
    let (mut tcp, _dns_worker) = tcp_pair(resolver, Service::Dns(dns)).await;
    tcp.write_u16(query.len() as u16).await.unwrap();
    tcp.write_all(query).await.unwrap();
    let mut response = vec![0; tcp.read_u16().await.unwrap() as usize];
    tcp.read_exact(&mut response).await.unwrap();
    for packet in [&response, &datagram] {
        assert_eq!(packet[..2], query[..2]);
        assert_eq!(packet[6..8], [0, 1]);
        assert!(packet.windows(2).any(|bytes| bytes == [198, 18]));
    }
    eprintln!("DNS  gateway.test -> Fake-IP over TCP and UDP");
    core.kill().await.unwrap();
}
