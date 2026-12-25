#[cfg(any(target_os = "macos", test))]
mod dhcp;
mod lan;
use lan::Lan;
#[cfg(target_os = "macos")]
mod macos;

use std::net::Ipv4Addr;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(unix)]
use std::time::Duration;

use axum::extract::{rejection::JsonRejection, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::sync::Mutex;

use crate::AppState;
use luzeflow_core::gateway::DEFAULT_SUBNET;

const DEFAULT_DNS: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);
#[cfg(unix)]
const SOCKET: &str = "/var/run/dev.luzeflow.gateway.sock";
#[cfg(unix)]
const TIMEOUT: Duration = Duration::from_secs(35);
#[cfg(unix)]
const MAX_FRAME: u32 = 4096;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Egress {
    #[default]
    Internet,
    Tailscale,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Settings {
    pub enabled: bool,
    pub interface_name: String,
    pub subnet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan: Option<Lan>,
    #[serde(default)]
    pub vlan_id: Option<u16>,
    #[serde(default)]
    pub egress: Egress,
    #[serde(default = "default_dns")]
    pub dns_server: Ipv4Addr,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale_ip: Option<Ipv4Addr>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            interface_name: String::new(),
            subnet: DEFAULT_SUBNET.into(),
            lan: None,
            vlan_id: None,
            egress: Egress::Internet,
            dns_server: DEFAULT_DNS,
            tailscale_ip: None,
        }
    }
}

fn default_dns() -> Ipv4Addr {
    DEFAULT_DNS
}

fn numbered_interface(name: &str, prefix: &str) -> bool {
    name.len() < 16
        && name.strip_prefix(prefix).is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        })
}

impl Settings {
    pub fn validate(&self) -> Result<(), &'static str> {
        if let Some(lan) = &self.lan {
            let network = self.address(0);
            if !network.is_private() || self.subnet != format!("{network}/24") {
                return Err("请使用规范的私有 IPv4 /24 网段。");
            }
            lan.validate(self)?;
        } else if self.subnet != DEFAULT_SUBNET {
            return Err("subnet_unsupported");
        }
        let valid_interface = numbered_interface(&self.interface_name, "en")
            || (self.vlan_id.is_none()
                && (numbered_interface(&self.interface_name, "vlan")
                    || (self.lan.is_some() && self.interface_name == "bridge0")));
        if (self.enabled || !self.interface_name.is_empty() || self.vlan_id.is_some())
            && !valid_interface
        {
            return Err("interface_required");
        }
        if self.vlan_id.is_some_and(|tag| !(1..=4094).contains(&tag)) {
            return Err("VLAN ID 必须在 1 到 4094 之间。");
        }
        let octets = self.dns_server.octets();
        if octets[0] == 0
            || octets[0] >= 224
            || self.dns_server.is_loopback()
            || self.dns_server.is_link_local()
            || if self.local_dns() {
                self.dns_server != self.address(1)
            } else {
                octets[..3] == self.address(0).octets()[..3]
            }
        {
            return Err("请输入网关客户端能访问的 IPv4 DNS 地址。");
        }
        if self.enabled && self.egress == Egress::Tailscale {
            let valid = self.tailscale_ip.is_some_and(|ip| {
                let [first, second, ..] = ip.octets();
                first == 100 && (64..=127).contains(&second)
            });
            if !valid {
                return Err("请先应用一个在线的 Tailscale 出口。");
            }
        } else if self.tailscale_ip.is_some() {
            return Err("当前出口设置无需 Tailscale 本机地址。");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Interface {
    name: String,
    label: String,
    dedicated: bool,
    supports_vlan: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    #[serde(flatten)]
    settings: Settings,
    helper_ready: bool,
    recovery_required: bool,
    interfaces: Vec<Interface>,
    active_interface: Option<String>,
    egress_interface: Option<String>,
    message: Option<String>,
}

impl View {
    pub fn unavailable(mut settings: Settings) -> Self {
        settings.enabled = false;
        settings.tailscale_ip = None;
        Self {
            settings,
            helper_ready: false,
            recovery_required: false,
            interfaces: Vec::new(),
            active_interface: None,
            egress_interface: None,
            message: None,
        }
    }
}

#[cfg(unix)]
#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    EnableGateway { settings: Settings },
    EnableResident { settings: Settings },
    Status,
    DisableGateway,
}

#[cfg(unix)]
#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
enum Reply {
    Ready {
        recovery_required: bool,
    },
    Running {
        interface: String,
        egress_interface: String,
    },
    Resident(Resident),
    Stopped,
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Resident {
    settings: Settings,
    interface: Option<String>,
    egress: Option<String>,
    message: Option<String>,
}

#[cfg(unix)]
async fn send(stream: &mut UnixStream, frame: &impl Serialize) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let data = serde_json::to_vec(frame)?;
    let length = u32::try_from(data.len()).unwrap_or(u32::MAX);
    if length > MAX_FRAME {
        return Err(std::io::Error::other("gateway frame too large"));
    }
    stream.write_u32(length).await?;
    stream.write_all(&data).await
}

#[cfg(unix)]
async fn receive<T: serde::de::DeserializeOwned>(stream: &mut UnixStream) -> std::io::Result<T> {
    use tokio::io::AsyncReadExt;
    let length = stream.read_u32().await?;
    read_frame(stream, length).await
}

#[cfg(unix)]
async fn read_frame<T: serde::de::DeserializeOwned>(
    stream: &mut UnixStream,
    length: u32,
) -> std::io::Result<T> {
    use tokio::io::AsyncReadExt;
    if length > MAX_FRAME {
        return Err(std::io::Error::other("gateway frame too large"));
    }
    let mut data = vec![0; length as usize];
    stream.read_exact(&mut data).await?;
    Ok(serde_json::from_slice(&data)?)
}

#[derive(Clone)]
pub(crate) struct Service(Arc<Mutex<Gateway>>);

struct Gateway {
    state: AppState,
    closing: bool,
    helper_ready: bool,
    recovery_required: bool,
    #[cfg(unix)]
    endpoint: PathBuf,
    #[cfg(unix)]
    owner: u32,
    #[cfg(unix)]
    active: Option<Session>,
    resident: Option<Resident>,
    interfaces: Vec<Interface>,
    message: Option<String>,
}

#[cfg(unix)]
struct Session {
    stream: UnixStream,
    settings: Settings,
    interface: String,
    egress_interface: String,
    selected_exit: Option<std::net::IpAddr>,
    id: uuid::Uuid,
}

impl Service {
    pub fn new(state: AppState) -> Self {
        let service = Self(Arc::new(Mutex::new(Gateway {
            state,
            closing: false,
            helper_ready: false,
            recovery_required: false,
            #[cfg(unix)]
            endpoint: PathBuf::from(SOCKET),
            #[cfg(unix)]
            owner: 0,
            #[cfg(unix)]
            active: None,
            resident: None,
            interfaces: Vec::new(),
            message: None,
        })));
        #[cfg(unix)]
        {
            let weak = Arc::downgrade(&service.0);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let Some(service) = weak.upgrade() else {
                        return;
                    };
                    let identity = {
                        let gateway = service.lock().await;
                        if gateway.closing {
                            return;
                        }
                        gateway.active.as_ref().and_then(|session| {
                            Some((
                                session.id,
                                session.settings.tailscale_ip?,
                                session.selected_exit?,
                            ))
                        })
                    };
                    if let Some((id, local, exit)) = identity {
                        if luzeflow_tailscale::gateway_exit().await != Ok((local, exit)) {
                            let mut gateway = service.lock().await;
                            if gateway
                                .active
                                .as_ref()
                                .is_some_and(|session| session.id == id)
                                && gateway.stop().await.is_ok()
                            {
                                gateway.message = Some(
                                    "Tailscale 出口已更换、离线或无法确认，网关已停止。".into(),
                                );
                            }
                        }
                    }
                }
            });
        }
        service
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/gateway", get(get_gateway).put(put_gateway))
            .with_state(self.clone())
    }

    pub async fn shutdown(&self) {
        let mut gateway = self.0.lock().await;
        gateway.closing = true;
        if gateway.resident.is_some() {
            return;
        }
        if let Err((_, Json(body))) = gateway.stop().await {
            eprintln!("网关退出恢复：{body}");
        }
    }
}

type ApiError = (StatusCode, Json<Value>);
const HELPER_UNAVAILABLE: &str = "网关助手尚未安装或不可用。";
const HELPER_REJECTED: &str = "网关助手连接中断，请查看状态后重试。";

async fn get_gateway(State(service): State<Service>) -> Result<Json<View>, ApiError> {
    let mut gateway = service.0.lock().await;
    gateway.refresh().await;
    gateway.view().map(Json)
}

async fn put_gateway(
    State(service): State<Service>,
    payload: Result<Json<Settings>, JsonRejection>,
) -> Result<Json<View>, ApiError> {
    let Json(settings) =
        payload.map_err(|_| error(StatusCode::BAD_REQUEST, "网关配置格式无效。"))?;
    settings
        .validate()
        .map_err(|message| error(StatusCode::BAD_REQUEST, message))?;
    let mut gateway = service.0.lock().await;
    gateway.update(settings).await?;
    gateway.view().map(Json)
}

impl Gateway {
    async fn refresh(&mut self) {
        #[cfg(unix)]
        {
            if let Some(message) = self.check_session().await {
                self.active = None;
                self.message = Some(message);
            }
            self.helper_ready = self.active.is_some();
            if self.active.is_none() {
                match request(
                    &self.endpoint,
                    self.owner,
                    Request::Status,
                    Duration::from_secs(5),
                )
                .await
                {
                    Ok(Reply::Resident(state)) => {
                        self.helper_ready = true;
                        self.recovery_required = state.interface.is_none();
                        self.message.clone_from(&state.message);
                        self.resident = Some(state);
                    }
                    Ok(Reply::Ready { recovery_required }) => {
                        self.resident = None;
                        self.helper_ready = true;
                        self.recovery_required = recovery_required;
                        if recovery_required && self.message.is_none() {
                            self.message = Some("上次网关退出时还有资源待清理。".into());
                        }
                    }
                    _ => {
                        if let Some(resident) = &mut self.resident {
                            resident.interface = None;
                            resident.egress = None;
                            self.recovery_required = true;
                            self.message =
                                Some("无法确认常驻网关状态，请刷新或停止常驻网关。".into());
                        }
                    }
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            self.interfaces = macos::interfaces().await.unwrap_or_default();
        }
    }

    #[cfg(unix)]
    async fn check_session(&mut self) -> Option<String> {
        use tokio::io::AsyncReadExt;
        let session = self.active.as_mut()?;
        let mut header = [0; 4];
        match session.stream.try_read(&mut header) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
            Err(_) | Ok(0) => Some(HELPER_REJECTED.into()),
            Ok(count) => {
                let reply = tokio::time::timeout(Duration::from_secs(1), async {
                    session.stream.read_exact(&mut header[count..]).await?;
                    read_frame(&mut session.stream, u32::from_be_bytes(header)).await
                })
                .await;
                Some(match reply {
                    Ok(Ok(Reply::Failed { message })) => message,
                    _ => HELPER_REJECTED.into(),
                })
            }
        }
    }

    fn view(&self) -> Result<View, ApiError> {
        let mut view = View::unavailable(self.state.gateway_settings().map_err(storage_error)?);
        view.interfaces = self.interfaces.clone();
        view.message.clone_from(&self.message);
        view.helper_ready = self.helper_ready;
        if let Some(resident) = &self.resident {
            view.settings = resident.settings.clone();
            view.settings.enabled = resident.interface.is_some();
            view.active_interface.clone_from(&resident.interface);
            view.egress_interface.clone_from(&resident.egress);
        }
        view.recovery_required = self.recovery_required;
        #[cfg(unix)]
        {
            if let Some(session) = &self.active {
                view.settings = session.settings.clone();
                view.settings.tailscale_ip = None;
                view.helper_ready = true;
                view.active_interface = Some(session.interface.clone());
                view.egress_interface = Some(session.egress_interface.clone());
            }
        }
        Ok(view)
    }

    async fn update(&mut self, settings: Settings) -> Result<(), ApiError> {
        if self.closing {
            return Err(error(StatusCode::SERVICE_UNAVAILABLE, "桌面会话正在关闭。"));
        }
        self.refresh().await;
        if !settings.enabled {
            if settings.resident() && !self.helper_ready && self.resident.is_none() {
                return Err(error(StatusCode::SERVICE_UNAVAILABLE, HELPER_UNAVAILABLE));
            }
            self.stop().await?;
            self.state.put_gateway(settings).map_err(storage_error)?;
            self.message = None;
            return Ok(());
        }
        #[cfg(unix)]
        {
            if let Some(session) = &self.active {
                return if session.settings == settings {
                    Ok(())
                } else {
                    Err(error(
                        StatusCode::CONFLICT,
                        "请先关闭网关，再更换入口或出口。",
                    ))
                };
            }
            if let Some(resident) = &self.resident {
                if resident.settings == settings {
                    return Ok(());
                }
                return Err(error(StatusCode::CONFLICT, "请先停止常驻网关。"));
            }
            if settings.resident() {
                match request(
                    &self.endpoint,
                    self.owner,
                    Request::EnableResident {
                        settings: settings.clone(),
                    },
                    TIMEOUT,
                )
                .await?
                {
                    Reply::Resident(state) => self.resident = Some(state),
                    Reply::Failed { message } => {
                        return Err(error(StatusCode::BAD_GATEWAY, message))
                    }
                    _ => return Err(error(StatusCode::BAD_GATEWAY, HELPER_REJECTED)),
                }
                self.helper_ready = true;
                self.recovery_required = false;
                if let Err(failure) = self.state.put_gateway(settings) {
                    self.stop().await?;
                    return Err(storage_error(failure));
                }
                self.message = None;
                return Ok(());
            }
            let selected_exit = if settings.egress == Egress::Tailscale {
                let (local, exit) = luzeflow_tailscale::gateway_exit()
                    .await
                    .map_err(|message| error(StatusCode::BAD_GATEWAY, message))?;
                if settings.tailscale_ip != Some(local) {
                    return Err(error(StatusCode::BAD_GATEWAY, "Tailscale 本机地址已变化。"));
                }
                Some(exit)
            } else {
                None
            };
            let mut session = start(&self.endpoint, settings.clone(), self.owner).await?;
            session.selected_exit = selected_exit;
            self.active = Some(session);
            self.recovery_required = false;
            if let Err(failure) = self.state.put_gateway(settings) {
                self.stop().await?;
                return Err(storage_error(failure));
            }
            self.message = None;
            Ok(())
        }
        #[cfg(not(unix))]
        Err(error(StatusCode::SERVICE_UNAVAILABLE, HELPER_UNAVAILABLE))
    }

    async fn stop(&mut self) -> Result<(), ApiError> {
        #[cfg(unix)]
        {
            let result = if let Some(session) = self.active.take() {
                stop(session).await
            } else if self.recovery_required || self.resident.is_some() {
                request(&self.endpoint, self.owner, Request::DisableGateway, TIMEOUT)
                    .await
                    .and_then(stopped)
            } else {
                return Ok(());
            };
            if let Err(failure) = result {
                let (_, Json(body)) = &failure;
                self.message = Some(body["message"].as_str().unwrap_or(HELPER_REJECTED).into());
                self.recovery_required = true;
                return Err(failure);
            }
            self.recovery_required = false;
            self.resident = None;
        }
        Ok(())
    }
}

#[cfg(unix)]
async fn connect(path: &Path, owner: u32) -> Result<UnixStream, ApiError> {
    tokio::time::timeout(Duration::from_secs(2), UnixStream::connect(path))
        .await
        .ok()
        .and_then(Result::ok)
        .filter(|socket| socket.peer_cred().is_ok_and(|cred| cred.uid() == owner))
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, HELPER_UNAVAILABLE))
}

#[cfg(unix)]
async fn request(
    path: &Path,
    owner: u32,
    frame: Request,
    limit: Duration,
) -> Result<Reply, ApiError> {
    let mut stream = connect(path, owner).await?;
    tokio::time::timeout(limit, async {
        send(&mut stream, &frame).await?;
        receive(&mut stream).await
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, HELPER_REJECTED))
}

#[cfg(unix)]
async fn start(path: &Path, settings: Settings, owner: u32) -> Result<Session, ApiError> {
    let mut stream = connect(path, owner).await?;
    let reply = tokio::time::timeout(TIMEOUT, async {
        send(
            &mut stream,
            &Request::EnableGateway {
                settings: settings.clone(),
            },
        )
        .await?;
        receive(&mut stream).await
    })
    .await
    .ok()
    .and_then(Result::ok);
    match reply {
        Some(Reply::Running {
            interface,
            egress_interface,
        }) => Ok(Session {
            stream,
            settings,
            interface,
            egress_interface,
            selected_exit: None,
            id: uuid::Uuid::new_v4(),
        }),
        Some(Reply::Failed { message }) => Err(error(StatusCode::BAD_GATEWAY, message)),
        _ => Err(error(StatusCode::BAD_GATEWAY, HELPER_REJECTED)),
    }
}

#[cfg(unix)]
async fn stop(mut session: Session) -> Result<(), ApiError> {
    use tokio::io::AsyncWriteExt;
    let reply = tokio::time::timeout(TIMEOUT, async {
        session.stream.shutdown().await?;
        receive(&mut session.stream).await
    })
    .await
    .ok()
    .and_then(Result::ok);
    reply
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, HELPER_REJECTED))
        .and_then(stopped)
}

#[cfg(unix)]
fn stopped(reply: Reply) -> Result<(), ApiError> {
    match reply {
        Reply::Stopped => Ok(()),
        Reply::Failed { message } => Err(error(StatusCode::BAD_GATEWAY, message)),
        _ => Err(error(StatusCode::BAD_GATEWAY, HELPER_REJECTED)),
    }
}

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({"message": message.into()})))
}

fn storage_error(_: crate::ControlPlaneError) -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "无法读取或保存网关配置。",
    )
}

#[cfg(target_os = "macos")]
pub async fn run_helper() -> Result<(), String> {
    macos::run_helper().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_virtual_adapter_configuration() {
        let settings = Settings {
            enabled: true,
            interface_name: "en7".into(),
            vlan_id: Some(4094),
            ..Settings::default()
        };
        assert_eq!(settings.validate(), Ok(()));
        for bad in ["en7\npass all", "bridge0", "utun5", "vlan3", "en", "-a"] {
            assert!(Settings {
                interface_name: bad.into(),
                ..settings.clone()
            }
            .validate()
            .is_err());
        }
        for bad in [0, 4095] {
            assert!(Settings {
                vlan_id: Some(bad),
                ..settings.clone()
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn requires_an_explicit_tailscale_address_in_the_right_mode() {
        let mut settings = Settings {
            enabled: true,
            interface_name: "en7".into(),
            egress: Egress::Tailscale,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        settings.tailscale_ip = Some(Ipv4Addr::new(100, 63, 0, 1));
        assert!(settings.validate().is_err());
        settings.tailscale_ip = Some(Ipv4Addr::new(100, 64, 1, 2));
        assert!(settings.validate().is_ok());
        settings.egress = Egress::Internet;
        assert!(settings.validate().is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn resident_readback_survives_desktop_shutdown_and_requires_explicit_stop() {
        use std::os::unix::fs::MetadataExt;
        use tokio::net::UnixListener;
        let directory = tempfile::tempdir().unwrap();
        let endpoint = directory.path().join("resident.sock");
        let listener = UnixListener::bind(&endpoint).unwrap();
        let service = Service::new(AppState::open(directory.path().join("config")).unwrap());
        let settings = Settings {
            enabled: true,
            interface_name: "bridge0".into(),
            subnet: "192.168.2.0/24".into(),
            lan: Some(Lan {
                always_on: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let runner = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(matches!(
                receive::<Request>(&mut socket).await.unwrap(),
                Request::Status
            ));
            send(
                &mut socket,
                &Reply::Ready {
                    recovery_required: false,
                },
            )
            .await
            .unwrap();
            let (mut socket, _) = listener.accept().await.unwrap();
            let Request::EnableResident { settings } = receive(&mut socket).await.unwrap() else {
                panic!("expected resident request")
            };
            let state = Resident {
                settings,
                interface: Some("bridge0".into()),
                egress: Some("en0".into()),
                message: None,
            };
            send(&mut socket, &Reply::Resident(state.clone()))
                .await
                .unwrap();
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(matches!(
                receive::<Request>(&mut socket).await.unwrap(),
                Request::Status
            ));
            send(&mut socket, &Reply::Resident(state)).await.unwrap();
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(matches!(
                receive::<Request>(&mut socket).await.unwrap(),
                Request::DisableGateway
            ));
            send(&mut socket, &Reply::Stopped).await.unwrap();
        });
        let owner = std::fs::metadata(&endpoint).unwrap().uid();
        {
            let mut gateway = service.0.lock().await;
            gateway.endpoint = endpoint.clone();
            gateway.owner = owner;
            gateway.update(settings.clone()).await.unwrap();
            assert_eq!(gateway.view().unwrap().settings, settings);
        }
        service.shutdown().await;
        let next = Service::new(AppState::open(directory.path().join("config")).unwrap());
        let mut gateway = next.0.lock().await;
        gateway.endpoint = endpoint;
        gateway.owner = owner;
        let mut stopped = settings;
        stopped.enabled = false;
        assert_eq!(gateway.state.gateway_settings().unwrap(), stopped);
        gateway.update(stopped.clone()).await.unwrap();
        assert_eq!(gateway.view().unwrap().settings, stopped);
        runner.await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn helper_readiness_and_stop_are_session_bound() {
        use std::os::unix::fs::MetadataExt;
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixListener;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("gateway.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let runner = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let uid = socket.peer_cred().unwrap().uid();
            let Request::EnableGateway { settings } = receive(&mut socket).await.unwrap() else {
                panic!("expected enable")
            };
            assert_eq!(settings.vlan_id, Some(45));
            send(
                &mut socket,
                &Reply::Running {
                    interface: "vlan90".into(),
                    egress_interface: "utun1".into(),
                },
            )
            .await
            .unwrap();
            let mut end = [0];
            assert_eq!(socket.read(&mut end).await.unwrap(), 0);
            send(&mut socket, &Reply::Stopped).await.unwrap();
            uid
        });
        let owner = std::fs::metadata(&path).unwrap().uid();
        let settings = Settings {
            enabled: true,
            interface_name: "en7".into(),
            vlan_id: Some(45),
            ..Settings::default()
        };
        let session = start(&path, settings, owner).await.unwrap();
        assert_eq!(session.interface, "vlan90");
        stop(session).await.unwrap();
        assert_eq!(runner.await.unwrap(), owner);
    }
}
