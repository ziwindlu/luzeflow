use std::{
    future::Future,
    io,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use luzeflow_tailscale::TailscaleStatus;
use reqwest::{Client, redirect::Policy};
use serde_json::{Map, Value};
use tauri::State;
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    process::{Child, Command},
    sync::Mutex,
    time::timeout,
};
use uuid::Uuid;

const GATEWAY_URL: &str = "http://127.0.0.1:9780/gateway";

pub(crate) struct GatewaySession {
    directory: PathBuf,
    client: Client,
    daemon: Mutex<Session>,
}

enum Session {
    Idle,
    Running { child: Child, token: String },
    Closed,
}

impl GatewaySession {
    pub(crate) fn new(directory: PathBuf) -> reqwest::Result<Self> {
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self {
            directory,
            client,
            daemon: Mutex::new(Session::Idle),
        })
    }

    async fn token(&self) -> Result<String, String> {
        let mut session = self.daemon.lock().await;
        match &mut *session {
            Session::Closed => return Err("网关会话正在退出。".into()),
            Session::Running { child, token } => {
                if child.try_wait().map_err(|_| "无法读取网关进程状态。")?.is_none() {
                    return Ok(token.clone());
                }
            }
            Session::Idle => {}
        }
        *session = Session::Idle;
        let program = std::env::current_exe()
            .map_err(|_| "无法定位桌面程序。")?
            .with_file_name(format!("luzeflowd{}", std::env::consts::EXE_SUFFIX));
        let token = Uuid::new_v4().to_string();
        let child = launch(&program, &self.directory, &token).await?;
        *session = Session::Running {
            child,
            token: token.clone(),
        };
        drop(session);
        Ok(token)
    }

    pub(crate) async fn shutdown(&self) -> Result<(), String> {
        let session = std::mem::replace(&mut *self.daemon.lock().await, Session::Closed);
        if let Session::Running { mut child, .. } = session {
            // EOF also reaches the daemon on a desktop crash. The daemon owns helper recovery.
            drop(child.stdin.take());
            let status = timeout(Duration::from_secs(90), child.wait())
                .await
                .map_err(|_| "网关进程仍在退出，请在下次打开时核对回收状态。")?
                .map_err(|_| "无法确认网关进程已退出。")?;
            if let Some(message) = diagnostic(&mut child).await {
                return Err(message);
            }
            if !status.success() {
                return Err(format!("网关进程异常退出（{status}）。"));
            }
        }
        Ok(())
    }
}

async fn launch(program: &Path, directory: &Path, token: &str) -> Result<Child, String> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(directory).map_err(|_| "无法创建网关数据目录。")?;
    let mut child = Command::new(program)
        .arg("--gateway-only")
        .arg(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "无法启动网关进程，请检查应用内的 luzeflowd。")?;
    let handshake = async {
        let input = child.stdin.as_mut().ok_or_else(|| io::Error::other("stdin"))?;
        input.write_all(format!("{token}\n").as_bytes()).await?;
        let output = child.stdout.take().ok_or_else(|| io::Error::other("stdout"))?;
        let mut ready = String::new();
        BufReader::new(output.take(32)).read_line(&mut ready).await?;
        Ok::<_, io::Error>(ready == "ready\n")
    };
    let reason = match timeout(Duration::from_secs(8), handshake).await {
        Ok(Ok(true)) => return Ok(child),
        Ok(_) => "网关进程未能建立桌面会话。",
        Err(_) => "网关进程启动超时。",
    };
    drop(child.stdin.take());
    let message = diagnostic(&mut child).await;
    let _ = child.kill().await;
    Err(message.unwrap_or_else(|| reason.into()))
}

async fn diagnostic(child: &mut Child) -> Option<String> {
    let mut message = String::new();
    let errors = child.stderr.take()?;
    timeout(Duration::from_secs(1), errors.take(2048).read_to_string(&mut message))
        .await
        .ok()?
        .ok()?;
    let message = message.trim();
    (!message.is_empty()).then(|| message.to_owned())
}

#[tauri::command]
pub(crate) async fn luzeflow_gateway_tailscale_status() -> TailscaleStatus {
    luzeflow_tailscale::status().await
}

#[tauri::command]
pub(crate) async fn luzeflow_tailscale_set_exit(ip: Option<String>) -> Result<TailscaleStatus, String> {
    luzeflow_tailscale::set_exit(ip).await
}

#[tauri::command]
pub(crate) async fn luzeflow_tailscale_publishing(
    change: Option<luzeflow_tailscale::publishing::Change>,
    expected: Option<luzeflow_tailscale::publishing::Published>,
) -> Result<luzeflow_tailscale::publishing::Published, String> {
    luzeflow_tailscale::publishing::publishing(change, expected).await
}

async fn gateway_payload(
    mut settings: Map<String, Value>,
    exit: impl Future<Output = Result<(Ipv4Addr, IpAddr), &'static str>> + Send,
) -> Result<Map<String, Value>, String> {
    settings.remove("tailscaleIp");
    if settings.get("enabled").and_then(Value::as_bool) == Some(true)
        && settings.get("egress").and_then(Value::as_str) == Some("tailscale")
    {
        let (local, _) = exit.await?;
        settings.insert("tailscaleIp".into(), Value::String(local.to_string()));
    }
    Ok(settings)
}

#[tauri::command]
pub(crate) async fn luzeflow_gateway(
    session: State<'_, GatewaySession>,
    settings: Option<Map<String, Value>>,
) -> Result<Value, String> {
    let token = session.token().await?;
    let request = if let Some(settings) = settings {
        let body = gateway_payload(settings, luzeflow_tailscale::gateway_exit()).await?;
        session.client.put(GATEWAY_URL).json(&body)
    } else {
        session.client.get(GATEWAY_URL)
    };
    let response = request
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| "无法连接网关进程，请刷新状态。")?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|_| format!("网关响应格式无效（HTTP {status}）。"))?;
    if status.is_success() {
        Ok(body)
    } else {
        Err(body["message"]
            .as_str()
            .map_or_else(|| format!("网关请求失败（HTTP {status}）。"), str::to_owned))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn only_tailscale_start_uses_a_verified_local_address() -> Result<(), Box<dyn std::error::Error>> {
        let settings = |enabled, egress| {
            serde_json::from_value::<Map<String, Value>>(json!({
                "enabled": enabled, "egress": egress, "tailscaleIp": "100.64.0.99"
            }))
        };
        for (enabled, egress) in [(true, "internet"), (false, "tailscale")] {
            let payload = gateway_payload(settings(enabled, egress)?, std::future::pending()).await?;
            assert!(!payload.contains_key("tailscaleIp"));
        }
        let local = Ipv4Addr::new(100, 64, 0, 1);
        let exit = IpAddr::V4(Ipv4Addr::new(100, 64, 0, 2));
        let start = settings(true, "tailscale")?;
        let payload = gateway_payload(start.clone(), async { Ok((local, exit)) }).await?;
        assert_eq!(payload["tailscaleIp"], "100.64.0.1");
        assert_eq!(
            gateway_payload(start, async { Err("offline") }).await,
            Err("offline".into())
        );
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn desktop_owns_one_stdin_session_and_waits_for_cleanup() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("verge-gateway-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir)?;
        let _cleanup = scopeguard::guard(&dir, |path| {
            let _ = std::fs::remove_dir_all(path);
        });
        let program = dir.join("daemon");
        let data = dir.join("data");
        std::fs::write(
            &program,
            r#"#!/bin/sh
set -eu
test "$#" -eq 2 && test "$1" = --gateway-only && test -d "$2" || exit 1
IFS= read -r token
test "$token" = fixture || exit 1
printf 'ready\n'
if IFS= read -r extra; then exit 1; fi
touch "$2/recovered"
"#,
        )?;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))?;
        let child = launch(&program, &data, "fixture").await?;
        let session = GatewaySession::new(data.clone())?;
        *session.daemon.lock().await = Session::Running {
            child,
            token: "fixture".into(),
        };
        assert_eq!(session.token().await?, "fixture");
        assert!(!data.join("recovered").exists());
        session.shutdown().await?;
        assert!(data.join("recovered").is_file());
        session.shutdown().await?;
        assert!(session.token().await.is_err());
        Ok(())
    }
}
