use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use luzeflowd::{ControlPlane, ControlPlaneConfig};
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{json, Value};
use tokio::task::JoinHandle;

const TOKEN: &str = "7c799c3f-588d-496a-9785-861a93d7dcab";
const VALIDATOR: &str = r#"#!/bin/sh
[ "$#" -eq 5 ] && [ "$1" = "-d" ] && [ "$3" = "-f" ] && [ "$5" = "-t" ] || exit 2
/bin/cp "$4" "$2/validated.yaml" || exit 2
if /usr/bin/grep -qF 'fixture-reject.test' "$4"; then
    printf '%s\n' 'time=fixture level=error msg="rules[0] [fixture] error: format invalid"' >&2
    exit 1
fi
exit 0
"#;

struct WorkbenchServer {
    url: String,
    client: reqwest::Client,
    task: JoinHandle<std::io::Result<()>>,
}

impl WorkbenchServer {
    async fn spawn(directory: &Path) -> Self {
        let validator = directory.join("fixture-validator");
        fs::write(&validator, VALIDATOR).unwrap();
        fs::set_permissions(&validator, fs::Permissions::from_mode(0o700)).unwrap();
        let plane = ControlPlane::bind_workbench(
            ControlPlaneConfig {
                listen_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                data_dir: directory.to_path_buf(),
                ca_trusted: false,
            },
            validator,
            TOKEN.into(),
        )
        .await
        .unwrap();
        Self {
            url: format!("http://{}/workbench", plane.listen_addr()),
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
            task: tokio::spawn(plane.serve()),
        }
    }

    async fn snapshot(&self) -> Value {
        let (status, body) = send(self.client.get(&self.url)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    async fn post(&self, action: Value) -> (StatusCode, Value) {
        send(self.client.post(&self.url).json(&action)).await
    }

    async fn apply(&self, action: Value) -> Value {
        let (status, body) = self.post(action).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }
}

impl Drop for WorkbenchServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn send(request: RequestBuilder) -> (StatusCode, Value) {
    let response = request.bearer_auth(TOKEN).send().await.unwrap();
    (response.status(), response.json().await.unwrap())
}

fn import(yaml: &str) -> Value {
    json!({"action": "importFile", "name": "subscription.yaml", "yaml": yaml})
}

fn save_user_rules(rules: &[&str], expected: &[&str]) -> Value {
    json!({"action": "saveUserRules", "rules": rules, "expectedRules": expected})
}

fn read_yaml(directory: &Path, relative: &str) -> Value {
    serde_yaml_ng::from_str(&fs::read_to_string(directory.join(relative)).unwrap()).unwrap()
}

fn assert_rules(
    snapshot: &Value,
    user: &[&str],
    subscription: &[&str],
    effective: &[&str],
    overridden: bool,
) {
    assert_eq!(snapshot["userRules"], json!(user));
    assert_eq!(snapshot["subscriptionRules"], json!(subscription));
    assert_eq!(snapshot["rules"], json!(effective));
    assert_eq!(snapshot["rulesOverridden"], overridden);
}

fn assert_runtime(directory: &Path, effective: &Value) {
    let runtime = read_yaml(directory, "kernel/validated.yaml");
    assert!(runtime.get("user-rules").is_none());
    assert_eq!(&runtime["rules"], effective);
}

#[tokio::test]
async fn custom_rules_survive_reimport_and_restart_without_rewriting_subscription() {
    let data = tempfile::tempdir().unwrap();
    let directory = data.path();
    let server = WorkbenchServer::spawn(directory).await;
    assert_rules(&server.snapshot().await, &[], &[], &[], false);

    let source = "rules: ['DOMAIN,subscription.test,DIRECT', 'MATCH,DIRECT']\n\
                  user-rules: ['DOMAIN,spoofed.test,REJECT']\n";
    let subscription = ["DOMAIN,subscription.test,DIRECT", "MATCH,DIRECT"];
    let stored_source = directory.join("subscriptions/current.yaml");
    let imported = server.apply(import(source)).await;
    assert_rules(&imported, &[], &subscription, &subscription, false);
    assert_runtime(directory, &imported["rules"]);

    let custom = ["DOMAIN,first.test,REJECT", "DOMAIN,second.test,DIRECT"];
    let saved = server.apply(save_user_rules(&custom, &[])).await;
    let expected = [custom[0], custom[1], subscription[0], subscription[1]];
    assert_rules(&saved, &custom, &subscription, &expected, false);
    assert_runtime(directory, &saved["rules"]);
    assert_eq!(
        read_yaml(directory, "overlay.yaml"),
        json!({"user-rules": custom})
    );
    assert_eq!(fs::read_to_string(&stored_source).unwrap(), source);

    let replacement = "rules: ['DOMAIN,refreshed.test,DIRECT', 'MATCH,REJECT']\n\
                       user-rules: {invalid: true}\n";
    let subscription = ["DOMAIN,refreshed.test,DIRECT", "MATCH,REJECT"];
    let expected = [custom[0], custom[1], subscription[0], subscription[1]];
    let refreshed = server.apply(import(replacement)).await;
    assert_rules(&refreshed, &custom, &subscription, &expected, false);
    assert_runtime(directory, &refreshed["rules"]);
    assert_eq!(fs::read_to_string(stored_source).unwrap(), replacement);
    drop(server);

    let reopened = WorkbenchServer::spawn(directory).await;
    assert_rules(
        &reopened.snapshot().await,
        &custom,
        &subscription,
        &expected,
        false,
    );
}

#[tokio::test]
async fn legacy_replacement_can_mask_malformed_subscription_rules_and_keeps_custom_rules() {
    let data = tempfile::tempdir().unwrap();
    let directory = data.path();
    fs::create_dir(directory.join("subscriptions")).unwrap();
    fs::write(
        directory.join("subscriptions/current.yaml"),
        "rules: ['DOMAIN,original.test,REJECT', 42, 'MATCH,DIRECT']\n",
    )
    .unwrap();
    let overlay_path = directory.join("overlay.yaml");
    fs::write(&overlay_path, "rules: []\n").unwrap();
    let server = WorkbenchServer::spawn(directory).await;
    let subscription = ["DOMAIN,original.test,REJECT", "MATCH,DIRECT"];
    assert_rules(&server.snapshot().await, &[], &subscription, &[], true);

    let custom = ["DOMAIN,custom.test,REJECT"];
    let saved = server.apply(save_user_rules(&custom, &[])).await;
    assert_rules(&saved, &custom, &subscription, &custom, true);
    assert_runtime(directory, &saved["rules"]);
    assert_eq!(
        read_yaml(directory, "overlay.yaml"),
        json!({"rules": [], "user-rules": custom})
    );

    let legacy = ["DOMAIN,legacy.test,DIRECT", "MATCH,REJECT"];
    let replaced = server
        .apply(json!({"action": "saveRules", "rules": legacy}))
        .await;
    let expected = [custom[0], legacy[0], legacy[1]];
    assert_rules(&replaced, &custom, &subscription, &expected, true);
    assert_runtime(directory, &replaced["rules"]);

    let before = fs::read(&overlay_path).unwrap();
    let (status, error) = server.post(json!({"action": "resetRules"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["message"], "Clash 规则须为字符串列表");
    assert_eq!(fs::read(&overlay_path).unwrap(), before);
    assert_rules(
        &server.snapshot().await,
        &custom,
        &subscription,
        &expected,
        true,
    );

    let refreshed = server.apply(import("rules: ['MATCH,DIRECT']\n")).await;
    assert_rules(&refreshed, &custom, &["MATCH,DIRECT"], &expected, true);
    let reset = server.apply(json!({"action": "resetRules"})).await;
    assert_rules(
        &reset,
        &custom,
        &["MATCH,DIRECT"],
        &[custom[0], "MATCH,DIRECT"],
        false,
    );
    assert_runtime(directory, &reset["rules"]);
    assert_eq!(
        read_yaml(directory, "overlay.yaml"),
        json!({"user-rules": custom})
    );
}

#[tokio::test]
async fn invalid_custom_rule_requests_preserve_disk_and_empty_save_removes_key() {
    let data = tempfile::tempdir().unwrap();
    let directory = data.path();
    let server = WorkbenchServer::spawn(directory).await;
    let imported = server.apply(import("proxies: []\n")).await;
    assert_rules(&imported, &[], &[], &[], false);
    let custom = ["DOMAIN,one.test,DIRECT", "DOMAIN,two.test,REJECT"];
    let saved = server.apply(save_user_rules(&custom, &[])).await;
    assert_rules(&saved, &custom, &[], &custom, false);
    let overlay_path = directory.join("overlay.yaml");
    let before = fs::read(&overlay_path).unwrap();

    for payload in [
        json!({"action": "saveUserRules", "rules": []}),
        json!({"action": "saveUserRules", "rules": [], "expected_rules": custom}),
        json!({"action": "saveUserRules", "rules": [], "expectedRules": [false]}),
        json!({"action": "saveUserRules", "rules": [42], "expectedRules": custom}),
        json!({"action": "saveUserRules", "rules": [], "expectedRules": custom, "extra": true}),
    ] {
        let (status, error) = server.post(payload).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["message"], "请求格式无效或超出大小限制");
    }
    let (status, error) = server
        .post(save_user_rules(&[], &[custom[1], custom[0]]))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(error["message"], "用户规则已变更，请刷新后重试");
    for rule in [" \t ", "MATCH,DIRECT\nMATCH,REJECT", "MATCH,DIRECT\r"] {
        let (status, error) = server.post(save_user_rules(&[rule], &custom)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(error["message"], "每条规则只能占一行，请移除空白规则");
    }
    assert_runtime(directory, &saved["rules"]);
    assert_eq!(fs::read(&overlay_path).unwrap(), before);

    let invalid = ["DOMAIN,fixture-reject.test,DIRECT"];
    let (status, error) = server.post(save_user_rules(&invalid, &custom)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["message"],
        "Clash Meta rejected rule 1 because its format is invalid"
    );
    assert_runtime(directory, &json!(invalid));
    assert_eq!(fs::read(&overlay_path).unwrap(), before);
    assert_rules(&server.snapshot().await, &custom, &[], &custom, false);

    let cleared = server.apply(save_user_rules(&[], &custom)).await;
    assert_rules(&cleared, &[], &[], &[], false);
    assert_eq!(read_yaml(directory, "overlay.yaml"), json!({}));
    assert!(read_yaml(directory, "kernel/validated.yaml")
        .get("rules")
        .is_none());
}

#[tokio::test]
async fn concurrent_custom_rule_edits_allow_only_one_save_from_the_same_order() {
    let data = tempfile::tempdir().unwrap();
    let directory = data.path();
    let server = WorkbenchServer::spawn(directory).await;
    server.apply(import("rules: ['MATCH,DIRECT']\n")).await;

    let (first, second) = tokio::join!(
        server.post(save_user_rules(&["DOMAIN,first.test,DIRECT"], &[])),
        server.post(save_user_rules(&["DOMAIN,second.test,REJECT"], &[])),
    );
    let (saved, stale) = if first.0 == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(saved.0, StatusCode::OK, "{}", saved.1);
    assert_eq!(stale.0, StatusCode::BAD_REQUEST);
    assert_eq!(stale.1["message"], "用户规则已变更，请刷新后重试");
    assert_eq!(server.snapshot().await["userRules"], saved.1["userRules"]);
    assert_eq!(
        read_yaml(directory, "overlay.yaml")["user-rules"],
        saved.1["userRules"]
    );
}
