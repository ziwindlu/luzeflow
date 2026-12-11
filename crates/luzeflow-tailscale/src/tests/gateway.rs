use super::*;

fn online_status() -> Value {
    let mut raw: Value = serde_json::from_slice(PEER_STATUS).unwrap();
    raw["ExitNodeStatus"] = json!({"ID": "online-id", "Online": true});
    raw
}

fn gateway_exit(raw: &Value) -> Result<(Ipv4Addr, IpAddr), &'static str> {
    CliStatus::parse(&serde_json::to_vec(raw).unwrap())
        .map_err(CliError::message)?
        .gateway_exit()
}

#[test]
fn returns_local_ipv4_and_the_address_of_the_selected_online_peer() {
    let mut raw = online_status();
    for (selection, expected_exit) in [
        (json!({"ID": "online-id"}), "100.64.0.2"),
        (json!({"TailscaleIPs": ["100.64.0.2/32"]}), "100.64.0.2"),
        (
            json!({"TailscaleIPs": ["fd7a:115c:a1e0::2/128"]}),
            "fd7a:115c:a1e0::2",
        ),
    ] {
        raw["ExitNodeStatus"] = selection;
        assert_eq!(
            gateway_exit(&raw),
            Ok((Ipv4Addr::new(100, 64, 0, 1), expected_exit.parse().unwrap()))
        );
    }
}

#[test]
fn reads_a_self_contained_exit_status_and_the_local_self_address() {
    let raw = json!({
        "BackendState": "Running",
        "Self": {"TailscaleIPs": ["fd7a:115c:a1e0::1", "100.127.0.1"]},
        "ExitNodeStatus": {"Online": true, "TailscaleIPs": ["100.64.0.0/10", "fd7a:115c:a1e0::9/128"]},
        "Peer": null
    });
    assert_eq!(
        gateway_exit(&raw),
        Ok((
            Ipv4Addr::new(100, 127, 0, 1),
            "fd7a:115c:a1e0::9".parse().unwrap()
        ))
    );
}

#[test]
fn requires_one_selected_online_peer_when_the_exit_status_is_absent() {
    let mut raw = online_status();
    raw["ExitNodeStatus"] = Value::Null;
    assert!(gateway_exit(&raw).is_err());
    raw["Peer"]["key:online"]["ExitNode"] = json!(true);
    assert_eq!(
        gateway_exit(&raw),
        Ok((Ipv4Addr::new(100, 64, 0, 1), "100.64.0.2".parse().unwrap()))
    );
    raw["Peer"]["key:offline"]["ExitNode"] = json!(true);
    assert!(gateway_exit(&raw).is_err());
    raw["Peer"]["key:online"]["ExitNode"] = json!(false);
    assert!(gateway_exit(&raw).is_err());
}

#[test]
fn rejects_an_offline_exit_even_when_another_source_reports_online() {
    let mut raw = online_status();
    raw["ExitNodeStatus"]["Online"] = json!(false);
    assert_eq!(gateway_exit(&raw), Err("当前 Tailscale 出口不在线。"));
    raw["ExitNodeStatus"] = json!({"ID": "offline-id", "Online": true});
    assert_eq!(gateway_exit(&raw), Err("当前 Tailscale 出口不在线。"));
}

#[test]
fn rejects_unconfirmed_or_conflicting_selection_records() {
    let mut raw = online_status();
    raw["Peer"]["key:online"]["ExitNode"] = json!(true);
    for selection in [
        json!({"Online": true}),
        json!({"ID": "missing", "Online": true}),
        json!({"ID": "offline-id", "Online": true}),
        json!({"ID": "missing", "Online": true, "TailscaleIPs": ["100.64.0.2/32"]}),
        json!({"ID": "online-id", "Online": true, "TailscaleIPs": ["100.64.0.9/32"]}),
    ] {
        raw["ExitNodeStatus"] = selection;
        assert_eq!(gateway_exit(&raw), Err(UNCONFIRMED_EXIT), "{raw}");
    }
    raw["Peer"] = Value::Null;
    for selection in [
        json!({"ID": "absent", "TailscaleIPs": ["100.64.0.9/32"]}),
        json!({"ID": "absent", "Online": true, "TailscaleIPs": ["100.64.0.0/24"]}),
    ] {
        raw["ExitNodeStatus"] = selection;
        assert_eq!(gateway_exit(&raw), Err(UNCONFIRMED_EXIT));
    }
}

#[test]
fn rejects_an_unavailable_local_client_or_local_address() {
    let mut raw = online_status();
    raw["Self"] = json!({"Online": false});
    assert_eq!(gateway_exit(&raw), Err("请先连接 Tailscale。"));
    raw["Self"] = Value::Null;
    raw["TailscaleIPs"] = json!(["100.63.255.255", "100.128.0.1", "fd7a:115c:a1e0::1"]);
    assert_eq!(
        gateway_exit(&raw),
        Err("Tailscale 尚无可用的本机 IPv4 地址。")
    );
}
