use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use reqwest::{Client, Response};
use serde_json::Value;
use tauri::State;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;

const CONTROL_URL: &str = "http://127.0.0.1:9780";

pub(crate) struct Bridge {
    client: Client,
    directory: PathBuf,
    binaries: PathBuf,
    daemon: Mutex<Option<Daemon>>,
}

struct Daemon {
    child: Child,
    token: String,
}

impl Bridge {
    pub(crate) fn new(directory: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        let executable = std::env::current_exe()?;
        let binaries = executable
            .parent()
            .ok_or("无法定位应用的程序目录")?
            .to_path_buf();
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(150))
            .build()?;
        Ok(Self {
            client,
            directory,
            binaries,
            daemon: Mutex::new(None),
        })
    }

    async fn session(&self) -> Result<String, String> {
        let mut daemon = self.daemon.lock().await;
        if let Some(existing) = daemon.as_mut() {
            if existing
                .child
                .try_wait()
                .map_err(|_| "无法读取控制面进程状态")?
                .is_none()
            {
                return Ok(existing.token.clone());
            }
        }
        *daemon = None;
        let started = self.launch().await?;
        let token = started.token.clone();
        *daemon = Some(started);
        Ok(token)
    }

    async fn launch(&self) -> Result<Daemon, String> {
        ensure_private_directory(&self.directory).map_err(|_| "无法创建 Luzeflow 数据目录")?;
        let program = self.binaries.join("luzeflowd");
        let kernel = self.binaries.join("clash-meta");
        if !program.is_file() || !kernel.is_file() {
            return Err("应用缺少控制面或 Clash Meta 内核，请使用完整的 Luzeflow.app".into());
        }
        let token = Uuid::new_v4().to_string();
        let mut child = Command::new(program)
            .arg(&self.directory)
            .arg(kernel)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| "无法启动本地控制面")?;
        let input = child.stdin.as_mut().ok_or("无法连接本地控制面进程")?;
        input
            .write_all(format!("{token}\n").as_bytes())
            .await
            .map_err(|_| "无法建立本地控制面会话")?;

        let output = child.stdout.take().ok_or("无法读取控制面启动状态")?;
        let mut announcement = String::new();
        match tokio::time::timeout(
            Duration::from_secs(8),
            BufReader::new(output.take(32)).read_line(&mut announcement),
        )
        .await
        {
            Ok(Ok(_)) if announcement == "ready\n" => Ok(Daemon { child, token }),
            Ok(_) => Err(startup_message(&mut child).await),
            Err(_) => {
                let _ = child.kill().await;
                Err("本地控制面启动超时".into())
            }
        }
    }
}

async fn startup_message(child: &mut Child) -> String {
    let mut message = String::new();
    if let Some(errors) = child.stderr.take() {
        let _ = tokio::time::timeout(
            Duration::from_secs(1),
            errors.take(512).read_to_string(&mut message),
        )
        .await;
    }
    let message = message.trim();
    if message.is_empty() {
        "本地控制面意外退出".into()
    } else {
        message.into()
    }
}

fn ensure_private_directory(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[tauri::command]
pub(crate) async fn workbench(
    bridge: State<'_, Bridge>,
    operation: Option<Value>,
) -> Result<Value, String> {
    let token = bridge.session().await?;
    let url = format!("{CONTROL_URL}/workbench");
    let network_toggle = operation.as_ref().is_some_and(|body| {
        matches!(body["action"].as_str(), Some("setSystemProxy" | "setTun"))
            && body["enabled"].is_boolean()
    });
    let request = match operation {
        Some(body) => bridge.client.post(url).json(&body),
        None => bridge.client.get(url),
    };
    let response = request
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| "本地控制面连接中断，请重试")?;
    if network_toggle && response.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE {
        let payload: Value = response.json().await.map_err(|_| "网络助手响应无效")?;
        if payload["code"] == "helper_unavailable" {
            return Err(open_network_installer(&bridge.binaries).await);
        }
        return Err(payload["message"].as_str().unwrap_or("网络助手暂时不可用").into());
    }
    read_response(response).await
}

#[cfg(target_os = "macos")]
async fn open_network_installer(binaries: &Path) -> String {
    let Some(contents) = binaries.parent() else {
        return "请从完整的 Luzeflow.app 安装网络助手。".into();
    };
    let package = contents.join("Resources/Luzeflow Network Helper.pkg");
    if !package.is_file() {
        return "应用缺少网络助手安装包，请重新打包或使用完整的 Luzeflow.app。".into();
    }
    let result = Command::new("/usr/bin/open")
        .args(["-a", "/System/Library/CoreServices/Installer.app"])
        .arg(package)
        .status()
        .await;
    if result.is_ok_and(|status| status.success()) {
        "已打开网络助手安装程序。请完成管理员授权，再回到概览重试。".into()
    } else {
        "无法打开网络助手安装程序。可在项目目录执行 make network-install，再重试。".into()
    }
}

#[cfg(not(target_os = "macos"))]
async fn open_network_installer(_: &Path) -> String {
    "系统代理与增强模式需要 macOS 网络助手。".into()
}

#[tauri::command]
pub(crate) async fn gateway(
    bridge: State<'_, Bridge>,
    settings: Option<Value>,
) -> Result<Value, String> {
    let token = bridge.session().await?;
    let url = format!("{CONTROL_URL}/gateway");
    let request = if let Some(settings) = settings {
        let mut settings = settings.as_object().cloned().ok_or("网关配置格式无效。")?;
        settings.remove("tailscaleIp");
        if settings.get("enabled").and_then(Value::as_bool) == Some(true)
            && settings.get("egress").and_then(Value::as_str) == Some("tailscale")
        {
            let ip = crate::tailscale::gateway_ip().await?;
            settings.insert("tailscaleIp".into(), Value::String(ip.to_string()));
        }
        bridge.client.put(url).json(&settings)
    } else {
        bridge.client.get(url)
    };
    let response = request.bearer_auth(token).send().await
        .map_err(|_| "本地控制面连接中断，请重试")?;
    read_response(response).await
}

async fn read_response(response: Response) -> Result<Value, String> {
    let status = response.status();
    let payload: Value = response
        .json()
        .await
        .map_err(|_| "本地控制面返回了无效响应")?;
    if status.is_success() {
        Ok(payload)
    } else {
        Err(payload
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("操作失败")
            .to_owned())
    }
}
