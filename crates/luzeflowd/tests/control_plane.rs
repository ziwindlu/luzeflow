use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use luzeflowd::{default_listen_addr, ControlPlane, ControlPlaneConfig, ControlPlaneError};
use serde_json::{json, Value};

struct TestServer {
    addr: SocketAddr,
    data_dir: tempfile::TempDir,
    client: reqwest::Client,
}

impl TestServer {
    async fn spawn() -> Self {
        Self::spawn_with_ca(false).await
    }

    async fn spawn_with_ca(ca_trusted: bool) -> Self {
        let data_dir = tempfile::tempdir().expect("temp data dir");
        let plane = ControlPlane::bind(ControlPlaneConfig {
            listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            data_dir: data_dir.path().to_path_buf(),
            ca_trusted,
        })
        .await
        .expect("bind control plane");
        let addr = plane.listen_addr();
        tokio::spawn(async move {
            plane.serve().await.expect("serve control plane");
        });
        Self {
            addr,
            data_dir,
            client: reqwest::Client::new(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    async fn get_json(&self, path: &str) -> (reqwest::StatusCode, Value) {
        let response = self
            .client
            .get(self.url(path))
            .send()
            .await
            .expect("GET response");
        let status = response.status();
        let body = response.json().await.expect("JSON body");
        (status, body)
    }

    async fn put_json(&self, path: &str, body: Value) -> (reqwest::StatusCode, Value) {
        let response = self
            .client
            .put(self.url(path))
            .json(&body)
            .send()
            .await
            .expect("PUT response");
        let status = response.status();
        let body = response.json().await.expect("JSON body");
        (status, body)
    }
}

#[tokio::test]
async fn health_returns_ok() {
    let server = TestServer::spawn().await;
    let (status, body) = server.get_json("/health").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body, json!({"status": "ok"}));
}

#[tokio::test]
async fn version_kernel_starts_with_clash_meta() {
    let server = TestServer::spawn().await;
    let (status, body) = server.get_json("/version").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["luzeflow"], "0.1.0");
    let kernel = body["kernel"].as_str().expect("kernel string");
    assert!(
        kernel.starts_with("Clash Meta"),
        "kernel must start with Clash Meta, got {kernel}"
    );
    assert_ne!(kernel, "mihomo");
    assert!(!kernel.to_ascii_lowercase().eq("mihomo"));
}

#[tokio::test]
async fn get_config_default_ports() {
    let server = TestServer::spawn().await;
    let (status, body) = server.get_json("/config").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["mixedPort"], 7890);
    assert_eq!(body["kernelApiPort"], 9090);
    assert_eq!(body["inspectPort"], 9782);
    assert_eq!(body["overlay"], json!({}));
}

#[tokio::test]
async fn put_config_roundtrip() {
    let server = TestServer::spawn().await;
    let overlay = json!({
        "mixed-port": 1080,
        "mode": "direct"
    });
    let (status, body) = server
        .put_json("/config", json!({ "overlay": overlay }))
        .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["mixedPort"], 1080);
    assert_eq!(body["overlay"], overlay);

    let (status, body) = server.get_json("/config").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["mixedPort"], 1080);
    assert_eq!(body["kernelApiPort"], 9090);
    assert_eq!(body["inspectPort"], 9782);
    assert_eq!(body["overlay"], overlay);
}

#[tokio::test]
async fn put_invalid_overlay_keeps_previous() {
    let server = TestServer::spawn().await;
    let previous = json!({ "mode": "direct" });
    let (status, body) = server
        .put_json("/config", json!({ "overlay": previous }))
        .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["overlay"], previous);

    let overlay_path = server.data_dir.path().join("overlay.yaml");
    let on_disk_before = std::fs::read_to_string(&overlay_path).expect("overlay.yaml");

    let (status, body) = server
        .put_json("/config", json!({ "overlay": { "inspect-port": true } }))
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(body, json!({ "message": "invalid_overlay" }));

    let (status, body) = server
        .put_json("/config", json!({ "overlay": ["not", "an", "object"] }))
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(body, json!({ "message": "invalid_overlay" }));

    let (status, body) = server.get_json("/config").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["overlay"], previous);
    let on_disk_after = std::fs::read_to_string(&overlay_path).expect("overlay.yaml");
    assert_eq!(on_disk_before, on_disk_after);
}

#[tokio::test]
async fn put_gateway_enabled_without_interface_is_400() {
    let server = TestServer::spawn().await;
    let (status, body) = server
        .put_json(
            "/gateway",
            json!({
                "enabled": true,
                "interfaceName": "",
                "subnet": "192.168.55.0/24"
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(body["message"], "interface_required");

    let (status, body) = server.get_json("/gateway").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "enabled": false,
            "interfaceName": "",
            "subnet": "192.168.55.0/24",
            "vlanId": null, "egress": "internet", "dnsServer": "1.1.1.1",
            "helperReady": false, "recoveryRequired": false,
            "activeInterface": null, "egressInterface": null, "interfaces": [], "message": null
        })
    );
}

#[tokio::test]
async fn put_gateway_bad_subnet_is_400() {
    let server = TestServer::spawn().await;
    let (status, body) = server
        .put_json(
            "/gateway",
            json!({
                "enabled": false,
                "interfaceName": "",
                "subnet": "10.0.0.0/24"
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(body["message"], "subnet_unsupported");
}

#[tokio::test]
async fn listen_address_is_loopback() {
    assert_eq!(
        default_listen_addr(),
        SocketAddr::from((Ipv4Addr::LOCALHOST, 9780))
    );

    let result = ControlPlane::bind(ControlPlaneConfig {
        listen_addr: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        data_dir: tempfile::tempdir()
            .expect("temp data dir")
            .path()
            .to_path_buf(),
        ca_trusted: false,
    })
    .await;
    assert!(
        matches!(result, Err(ControlPlaneError::ListenNotLoopback)),
        "0.0.0.0 must be rejected"
    );

    let server = TestServer::spawn().await;
    assert_eq!(server.addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_ne!(server.addr.port(), 0);
}

#[tokio::test]
async fn put_inspect_enabled_with_empty_allowed_hosts_is_ok() {
    let server = TestServer::spawn_with_ca(true).await;
    let (status, body) = server.get_json("/inspect").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "enabled": false,
            "listenPort": 9782,
            "allowedHosts": []
        })
    );

    let (status, body) = server
        .put_json(
            "/inspect",
            json!({
                "enabled": true,
                "listenPort": 9782,
                "allowedHosts": []
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["enabled"], true);
    assert_eq!(body["allowedHosts"], json!([]));
}

#[tokio::test]
async fn inspect_and_gateway_persist_spec_overlay_keys() {
    let server = TestServer::spawn_with_ca(true).await;
    let (status, _) = server
        .put_json(
            "/inspect",
            json!({
                "enabled": true,
                "listenPort": 9782,
                "allowedHosts": ["example.com"]
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::OK);

    let (status, _) = server
        .put_json(
            "/gateway",
            json!({
                "enabled": true,
                "interfaceName": "en9",
                "subnet": "192.168.55.0/24"
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::SERVICE_UNAVAILABLE);
    let (status, _) = server
        .put_json(
            "/gateway",
            json!({
                "enabled": false, "interfaceName": "en9", "subnet": "192.168.55.0/24",
                "vlanId": 55, "egress": "tailscale", "dnsServer": "9.9.9.9",
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::OK);

    let overlay =
        std::fs::read_to_string(server.data_dir.path().join("overlay.yaml")).expect("overlay.yaml");
    assert!(overlay.contains("enable: true"), "{overlay}");
    assert!(overlay.contains("allowed-hosts:"), "{overlay}");
    assert!(overlay.contains("interface-name: en9"), "{overlay}");
    assert!(!overlay.contains("enabled:"), "{overlay}");
    assert!(!overlay.contains("allowedHosts"), "{overlay}");
    assert!(!overlay.contains("interfaceName"), "{overlay}");

    let (status, body) = server.get_json("/config").await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body["overlay"]["inspect"]["enable"], true);
    assert_eq!(
        body["overlay"]["inspect"]["allowed-hosts"],
        json!(["example.com"])
    );
    assert_eq!(body["overlay"]["gateway"]["interface-name"], "en9");
    assert_eq!(body["overlay"]["gateway"]["enable"], false);
    assert_eq!(body["overlay"]["gateway"]["vlan-id"], 55);
    let (_, gateway) = server.get_json("/gateway").await;
    assert_eq!(gateway["egress"], "tailscale");
    assert_eq!(gateway["dnsServer"], "9.9.9.9");
    assert_eq!(gateway["enabled"], false);
}

#[tokio::test]
async fn put_inspect_without_ca_is_409() {
    let server = TestServer::spawn().await;
    let (status, body) = server
        .put_json(
            "/inspect",
            json!({
                "enabled": true,
                "listenPort": 9782,
                "allowedHosts": ["example.com"]
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::CONFLICT);
    assert_eq!(body["message"], "ca_not_trusted");
}

#[tokio::test]
async fn put_inspect_wildcard_host_is_400() {
    let server = TestServer::spawn().await;
    let (status, body) = server
        .put_json(
            "/inspect",
            json!({
                "enabled": false,
                "listenPort": 9782,
                "allowedHosts": ["*.example.com"]
            }),
        )
        .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(body["message"], "wildcard_host");
}

#[tokio::test]
async fn import_non_mapping_subscription_is_rejected() {
    let data_dir = tempfile::tempdir().expect("temp data dir");
    let state = luzeflowd::AppState::open(data_dir.path().to_path_buf()).expect("open");
    let err = state
        .import_subscription("- just a list\n")
        .expect_err("non mapping");
    match err {
        luzeflowd::ControlPlaneError::Storage(message) => {
            assert_eq!(message, "subscription_not_mapping");
        }
        other => panic!("unexpected {other}"),
    }
    assert!(!data_dir.path().join("subscriptions/current.yaml").exists());
}
