use std::net::{IpAddr, Ipv4Addr};

use luzeflow_core::control::{is_loopback, HOST, PORT};

#[test]
fn control_plane_is_loopback_9780() {
    assert_eq!(HOST, "127.0.0.1");
    assert_eq!(PORT, 9780);
    assert!(is_loopback(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    assert!(!is_loopback(IpAddr::V4(Ipv4Addr::UNSPECIFIED)));
}
