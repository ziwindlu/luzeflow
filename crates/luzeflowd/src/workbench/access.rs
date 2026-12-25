use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum State {
    #[default]
    Off,
    On,
    RecoveryRequired,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(super) struct Mode {
    pub state: State,
    pub message: Option<String>,
}

impl Mode {
    fn uncertain(&mut self, reason: &str) {
        self.state = State::RecoveryRequired;
        self.message = Some(reason.to_owned());
    }

    pub fn confirmed(&self) -> Option<bool> {
        match self.state {
            State::On => Some(true),
            State::Off => Some(false),
            State::RecoveryRequired => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Status,
    EnableProxy(u16),
    DisableProxy,
    PrepareTun,
    ActivateTun,
    WithdrawTun,
    DisableTun,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Reply {
    success: bool,
    conflict: bool,
    message: Option<String>,
    system_proxy: Mode,
    tun: Mode,
    device: Option<String>,
    uplink: Option<String>,
    ipv6: Option<bool>,
}

#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "Only macOS supports TUN handoff")
)]
pub(super) struct Tunnel {
    pub fd: OwnedFd,
    pub device: String,
    pub uplink: String,
    pub ipv6: bool,
}

#[derive(Debug)]
pub(super) struct NetworkError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl From<String> for NetworkError {
    fn from(message: String) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "invalid_request",
            message,
        }
    }
}

impl From<&str> for NetworkError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl NetworkError {
    pub fn unavailable() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "helper_unavailable",
            message: "网络助手尚未安装或连接已中断，请检查助手后重试。".into(),
        }
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            code: "helper_failed",
            message: message.into(),
        }
    }

    pub fn kernel(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "kernel_unavailable",
            message: message.into(),
        }
    }
}

pub(super) trait Transport: Send {
    fn request(&mut self, command: Command) -> Result<(Reply, Option<OwnedFd>), NetworkError>;
}

pub(super) struct Network {
    transport: Arc<Mutex<Box<dyn Transport>>>,
    pub proxy: Mode,
    pub tun: Mode,
    pub first_probe: bool,
    pub tun_kernel: bool,
}

impl Network {
    pub fn new(proxy_pending: bool, tun_pending: bool) -> Self {
        let mut network = Self {
            transport: Arc::new(Mutex::new(Box::<platform::Client>::default())),
            proxy: Mode::default(),
            tun: Mode::default(),
            first_probe: true,
            tun_kernel: false,
        };
        if proxy_pending {
            network.proxy.uncertain("正在核对上次会话的系统代理。");
        }
        if tun_pending {
            network.tun.uncertain("正在核对上次会话的增强模式。");
        }
        network
    }

    pub fn needs_check(&self) -> bool {
        self.first_probe
            || self.tun_kernel
            || self.proxy.state != State::Off
            || self.tun.state != State::Off
    }

    pub async fn request(&mut self, command: Command) -> Result<Option<Tunnel>, NetworkError> {
        self.first_probe = false;
        let transport = self.transport.clone();
        let result = tokio::task::spawn_blocking(move || {
            transport
                .lock()
                .map_err(|_| NetworkError::unavailable())?
                .request(command)
        })
        .await
        .unwrap_or_else(|_| Err(NetworkError::unavailable()));
        let (reply, descriptor) = match result {
            Ok(value) => value,
            Err(error) => {
                if self.proxy.state != State::Off
                    || matches!(command, Command::EnableProxy(_) | Command::DisableProxy)
                {
                    self.proxy.uncertain(&error.message);
                }
                if self.tun.state != State::Off
                    || self.tun_kernel
                    || matches!(
                        command,
                        Command::PrepareTun
                            | Command::ActivateTun
                            | Command::WithdrawTun
                            | Command::DisableTun
                    )
                {
                    self.tun.uncertain(&error.message);
                }
                return Err(error);
            }
        };
        self.proxy = reply.system_proxy;
        self.tun = reply.tun;
        if !reply.success {
            let message = reply.message.unwrap_or_else(|| "网络助手操作失败。".into());
            return Err(if reply.conflict {
                NetworkError {
                    status: StatusCode::CONFLICT,
                    code: "network_conflict",
                    message,
                }
            } else {
                NetworkError::failed(message)
            });
        }
        if command == Command::PrepareTun {
            match (descriptor, reply.device, reply.uplink, reply.ipv6) {
                (Some(fd), Some(device), Some(uplink), Some(ipv6))
                    if device.strip_prefix("utun").is_some_and(|number| {
                        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
                    }) && !uplink.is_empty()
                        && uplink.len() < 16
                        && uplink.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
                {
                    return Ok(Some(Tunnel {
                        fd,
                        device,
                        uplink,
                        ipv6,
                    }));
                }
                _ => return Err(NetworkError::failed("网络助手未返回有效的 TUN 设备。")),
            }
        }
        Ok(None)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::{c_char, c_int, c_void, CStr};
    use std::os::fd::FromRawFd;
    use std::ptr::NonNull;

    extern "C" {
        fn lf_net_connect() -> *mut c_void;
        fn lf_net_close(client: *mut c_void);
        fn lf_net_request(
            client: *mut c_void,
            action: *const c_char,
            port: u16,
            fd: *mut c_int,
            reply: *mut c_char,
            capacity: usize,
        ) -> c_int;
    }

    #[derive(Default)]
    pub(super) struct Client(Option<NonNull<c_void>>);

    unsafe impl Send for Client {}

    impl Drop for Client {
        fn drop(&mut self) {
            if let Some(client) = self.0.take() {
                unsafe { lf_net_close(client.as_ptr()) };
            }
        }
    }

    impl Transport for Client {
        fn request(&mut self, command: Command) -> Result<(Reply, Option<OwnedFd>), NetworkError> {
            let packaged = std::env::current_exe()
                .is_ok_and(|path| path.ends_with("Contents/MacOS/luzeflowd"));
            if !packaged || unsafe { libc::geteuid() } == 0 {
                return Err(NetworkError::unavailable());
            }
            let (operation, port) = match command {
                Command::Status => (c"status", 0),
                Command::EnableProxy(port) => (c"enableProxy", port),
                Command::DisableProxy => (c"disableProxy", 0),
                Command::PrepareTun => (c"prepareTun", 0),
                Command::ActivateTun => (c"activateTun", 0),
                Command::WithdrawTun => (c"withdrawTun", 0),
                Command::DisableTun => (c"disableTun", 0),
            };
            if self.0.is_none() {
                self.0 = NonNull::new(unsafe { lf_net_connect() });
            }
            let client = self.0.ok_or_else(NetworkError::unavailable)?;
            let mut descriptor = -1;
            let mut buffer = [0u8; 16 * 1024];
            let status = unsafe {
                lf_net_request(
                    client.as_ptr(),
                    operation.as_ptr(),
                    port,
                    &mut descriptor,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            let descriptor = (descriptor >= 0).then(|| unsafe { OwnedFd::from_raw_fd(descriptor) });
            if status != 0 {
                *self = Self::default();
                return Err(NetworkError::unavailable());
            }
            let payload = CStr::from_bytes_until_nul(&buffer)
                .map_err(|_| NetworkError::failed("网络助手响应无效。"))?;
            let reply = serde_json::from_slice(payload.to_bytes())
                .map_err(|_| NetworkError::failed("网络助手返回了未知状态。"))?;
            Ok((reply, descriptor))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{Action, Workbench};
    use crate::AppState;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};

    struct Script(VecDeque<(Command, Result<Reply, NetworkError>)>);

    impl Transport for Script {
        fn request(&mut self, command: Command) -> Result<(Reply, Option<OwnedFd>), NetworkError> {
            let (expected, result) = self.0.pop_front().expect("unexpected helper request");
            assert_eq!(expected, command);
            result.map(|reply| (reply, None))
        }
    }

    fn state(proxy: &str, tun: &str) -> Reply {
        serde_json::from_value(json!({
            "success": true, "conflict": false, "systemProxy": {"state": proxy},
            "tun": {"state": tun}
        }))
        .unwrap()
    }

    fn workbench(
        directory: &Path,
        script: Vec<(Command, Result<Reply, NetworkError>)>,
    ) -> Workbench {
        let store = AppState::open(directory.to_path_buf()).unwrap();
        let mut workbench =
            Workbench::new(directory.to_owned(), store, PathBuf::from("/usr/bin/false")).unwrap();
        workbench.network.transport = Arc::new(Mutex::new(Box::new(Script(script.into()))));
        workbench
    }

    #[tokio::test]
    async fn enabling_requires_a_profile_and_a_ready_kernel_before_contacting_helper() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = workbench(directory.path(), vec![]);
        for action in [
            Action::SetSystemProxy { enabled: true },
            Action::SetTun { enabled: true },
        ] {
            assert!(service
                .execute(action)
                .await
                .unwrap_err()
                .message
                .contains("订阅"));
        }
        service
            .state
            .import_subscription("rules: ['MATCH,DIRECT']")
            .unwrap();
        let mut service = workbench(directory.path(), vec![]);
        assert_eq!(
            service.set_tun(true).await.unwrap_err().code,
            "kernel_unavailable"
        );
        assert_eq!(
            service.set_system_proxy(true).await.unwrap_err().code,
            "kernel_unavailable"
        );
    }

    #[tokio::test]
    async fn restart_reconciles_old_overlay_without_enabling_any_mode() {
        let directory = tempfile::tempdir().unwrap();
        let store = AppState::open(directory.path().to_path_buf()).unwrap();
        store.sync_network_modes(Some(true), Some(true)).unwrap();
        let mut service = workbench(
            directory.path(),
            vec![(Command::Status, Ok(state("off", "off")))],
        );
        let snapshot = service.snapshot().await;
        assert_eq!(snapshot.system_proxy.state, State::Off);
        assert_eq!(snapshot.tun.state, State::Off);
        let overlay = service.state.overlay().unwrap();
        assert_eq!(overlay["system-proxy"]["enable"], false);
        assert_eq!(overlay["tun"]["enable"], false);
    }

    #[tokio::test]
    async fn failed_restoration_is_visible_and_retriable_without_a_running_kernel() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = workbench(
            directory.path(),
            vec![
                (Command::Status, Ok(state("on", "off"))),
                (Command::DisableProxy, Err(NetworkError::unavailable())),
                (Command::Status, Ok(state("recoveryRequired", "off"))),
                (Command::DisableProxy, Ok(state("off", "off"))),
            ],
        );
        service.state.sync_network_modes(Some(true), None).unwrap();
        assert!(service.set_system_proxy(false).await.is_err());
        assert_eq!(service.network.proxy.state, State::RecoveryRequired);
        assert_eq!(
            service.state.overlay().unwrap()["system-proxy"]["enable"],
            true
        );
        service.set_system_proxy(false).await.unwrap();
        assert_eq!(service.network.proxy.state, State::Off);
        assert_eq!(
            service.state.overlay().unwrap()["system-proxy"]["enable"],
            false
        );
    }

    #[tokio::test]
    async fn shutdown_withdraws_both_modes_in_order_and_is_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let mut service = workbench(
            directory.path(),
            vec![
                (Command::Status, Ok(state("on", "on"))),
                (Command::DisableProxy, Ok(state("off", "on"))),
                (Command::WithdrawTun, Ok(state("off", "recoveryRequired"))),
                (Command::DisableTun, Ok(state("off", "off"))),
            ],
        );
        service.network.request(Command::Status).await.unwrap();
        service.stop().await.unwrap();
        service.stop().await.unwrap();
        assert_eq!(service.network.proxy.state, State::Off);
        assert_eq!(service.network.tun.state, State::Off);
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;

    #[derive(Default)]
    pub(super) struct Client;

    impl Transport for Client {
        fn request(&mut self, _: Command) -> Result<(Reply, Option<OwnedFd>), NetworkError> {
            Err(NetworkError::unavailable())
        }
    }
}
