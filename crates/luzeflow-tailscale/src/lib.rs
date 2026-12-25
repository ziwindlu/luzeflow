pub mod publishing;

use std::{
    collections::BTreeMap,
    env, io,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{process::Command, sync::Mutex, time::timeout};

const APP_CLI: &str = "Applications/Tailscale.app/Contents/MacOS/Tailscale";
const CLI_TIMEOUT: Duration = Duration::from_secs(5);
const UNCONFIRMED_EXIT: &str = "无法确认当前 Tailscale 出口。";
static EXIT_CHANGE: Mutex<()> = Mutex::const_new(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TailscaleStatus {
    state: State,
    ips: Vec<String>,
    exits: Vec<Exit>,
    current_exit: Option<String>,
    message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Missing,
    Unavailable,
    Disconnected,
    Connected,
}

#[derive(Serialize)]
struct Exit {
    name: String,
    ip: String,
    online: bool,
}

pub async fn status() -> TailscaleStatus {
    let cli = match find_cli() {
        Ok(cli) => cli,
        Err(error) => return error.into(),
    };
    read_status(&cli).await.map_or_else(Into::into, Into::into)
}

pub async fn gateway_exit() -> Result<(Ipv4Addr, IpAddr), &'static str> {
    let cli = find_cli().map_err(CliError::message)?;
    read_status(&cli)
        .await
        .map_err(CliError::message)?
        .gateway_exit()
}

pub async fn set_exit(ip: Option<String>) -> Result<TailscaleStatus, String> {
    let _change = EXIT_CHANGE.lock().await;
    let cli = find_cli().map_err(CliError::message)?;
    let requested = match ip {
        Some(ip) => {
            let status = read_status(&cli).await.map_err(CliError::message)?;
            Some(status.validate_exit(&ip)?)
        }
        None => None,
    };
    let flag = exit_flag(requested);
    run_cli(&cli, &["set", &flag])
        .await
        .map_err(|error| format!("无法确认 Tailscale 出口是否已更新。{}", error.message()))?;
    read_status(&cli).await.map(Into::into).map_err(|error| {
        format!(
            "Tailscale 已接受出口设置，刷新状态失败。{}",
            error.message()
        )
    })
}

fn cli_paths() -> impl Iterator<Item = PathBuf> {
    let user_app = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join(APP_CLI));

    std::iter::once(Path::new("/").join(APP_CLI))
        .chain(user_app)
        .chain(
            [
                "/opt/homebrew/bin/tailscale",
                "/usr/local/bin/tailscale",
                "/opt/local/bin/tailscale",
            ]
            .map(PathBuf::from),
        )
}

fn find_cli() -> Result<PathBuf, CliError> {
    for cli in cli_paths() {
        match cli.metadata() {
            Ok(metadata) if metadata.is_file() => return Ok(cli),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(CliError::Missing)
}

fn exit_flag(ip: Option<IpAddr>) -> String {
    match ip {
        Some(ip) => format!("--exit-node={ip}"),
        None => "--exit-node=".to_owned(),
    }
}

async fn read_status(cli: &Path) -> Result<CliStatus, CliError> {
    let output = run_cli(cli, &["status", "--json"]).await?;
    CliStatus::parse(&output)
}

async fn run_cli(cli: &Path, args: &[&str]) -> Result<Vec<u8>, CliError> {
    check_cli_permissions(cli)?;
    let output = timeout(
        CLI_TIMEOUT,
        Command::new(cli)
            .args(args)
            .env("TAILSCALE_BE_CLI", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| CliError::TimedOut)??;

    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(CliError::CommandFailed)
    }
}

#[cfg(unix)]
fn check_cli_permissions(cli: &Path) -> Result<(), CliError> {
    use std::os::unix::fs::MetadataExt;

    let (uid, euid) = unsafe { (libc::getuid(), libc::geteuid()) };
    require_unprivileged_cli(uid, euid, cli.metadata()?.mode())
}

#[cfg(unix)]
fn require_unprivileged_cli(
    uid: libc::uid_t,
    euid: libc::uid_t,
    mode: u32,
) -> Result<(), CliError> {
    if uid == 0 || uid != euid || mode & 0o6000 != 0 {
        return Err(CliError::Privileged);
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_cli_permissions(_cli: &Path) -> Result<(), CliError> {
    Err(CliError::Privileged)
}

#[derive(Debug)]
enum CliError {
    Missing,
    Privileged,
    LaunchFailed,
    TimedOut,
    CommandFailed,
    InvalidStatus,
    InUseOtherUser,
}

impl CliError {
    fn message(self) -> &'static str {
        match self {
            Self::Missing => "未找到 Tailscale CLI。",
            Self::Privileged => "Tailscale CLI 需要以普通用户权限运行。",
            Self::LaunchFailed => "无法运行 Tailscale CLI。",
            Self::TimedOut => "Tailscale CLI 请求超时。",
            Self::CommandFailed => "Tailscale CLI 返回错误。",
            Self::InvalidStatus => "无法识别 Tailscale 返回的状态。",
            Self::InUseOtherUser => "Tailscale 正由其他用户使用。",
        }
    }
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            _ => Self::LaunchFailed,
        }
    }
}

impl From<CliError> for TailscaleStatus {
    fn from(error: CliError) -> Self {
        Self {
            state: match error {
                CliError::Missing => State::Missing,
                _ => State::Unavailable,
            },
            ips: Vec::new(),
            exits: Vec::new(),
            current_exit: None,
            message: Some(error.message().to_owned()),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CliStatus {
    backend_state: BackendState,
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "Self")]
    local: Option<CliPeer>,
    peer: Option<BTreeMap<String, CliPeer>>,
    exit_node_status: Option<CliExit>,
}

#[derive(Deserialize, PartialEq)]
enum BackendState {
    NoState,
    InUseOtherUser,
    NeedsLogin,
    NeedsMachineAuth,
    Stopped,
    Starting,
    Running,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CliPeer {
    #[serde(rename = "ID")]
    id: Option<String>,
    host_name: Option<String>,
    #[serde(rename = "DNSName")]
    dns_name: Option<String>,
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(default)]
    exit_node: bool,
    exit_node_option: Option<bool>,
    online: Option<bool>,
}

#[derive(Deserialize)]
struct CliExit {
    #[serde(rename = "ID")]
    id: Option<String>,
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "Online")]
    online: Option<bool>,
}

impl CliExit {
    fn ips(&self) -> impl Iterator<Item = IpAddr> + '_ {
        self.tailscale_ips
            .iter()
            .flatten()
            .filter_map(|ip| host_ip(ip))
    }

    fn ip(&self, peer: Option<&CliPeer>) -> Option<IpAddr> {
        peer.and_then(|peer| preferred_ip(peer.ips()))
            .or_else(|| preferred_ip(self.ips()))
    }
}

impl CliStatus {
    fn parse(output: &[u8]) -> Result<Self, CliError> {
        let status: Self = serde_json::from_slice(output).map_err(|_| CliError::InvalidStatus)?;
        if status.backend_state == BackendState::InUseOtherUser {
            return Err(CliError::InUseOtherUser);
        }
        Ok(status)
    }

    fn peers(&self) -> impl Iterator<Item = &CliPeer> {
        self.peer.iter().flat_map(BTreeMap::values)
    }

    fn current_exit(&self) -> Option<IpAddr> {
        if let Some(exit) = &self.exit_node_status {
            let peer = exit
                .id
                .as_deref()
                .filter(|id| !id.is_empty())
                .and_then(|id| self.peers().find(|peer| peer.id.as_deref() == Some(id)));
            if let Some(ip) = exit.ip(peer) {
                return Some(ip);
            }
        }

        self.peers()
            .filter(|peer| peer.exit_node)
            .find_map(|peer| preferred_ip(peer.ips()))
    }

    fn validate_exit(&self, ip: &str) -> Result<IpAddr, &'static str> {
        let ip: IpAddr = ip
            .parse()
            .map_err(|_| "请输入 Tailscale 出口节点的 IP 地址。")?;
        if self.backend_state != BackendState::Running {
            return Err("请先连接 Tailscale，再选择出口节点。");
        }

        let eligible = self
            .peers()
            .filter(|peer| peer.exit_node_option == Some(true) && peer.online == Some(true))
            .any(|peer| peer.ips().any(|address| address == ip));
        if !eligible {
            return Err("所选 IP 当前无法用作在线 Tailscale 出口。");
        }
        Ok(ip)
    }

    fn gateway_exit(&self) -> Result<(Ipv4Addr, IpAddr), &'static str> {
        if self.backend_state != BackendState::Running
            || self.local.as_ref().and_then(|peer| peer.online) == Some(false)
        {
            return Err("请先连接 Tailscale。");
        }
        let selected = self.online_exit()?;
        let local = parse_ips(self.tailscale_ips.as_deref())
            .chain(self.local.iter().flat_map(CliPeer::ips))
            .find_map(|address| {
                let IpAddr::V4(ip) = address else {
                    return None;
                };
                let [first, second, ..] = ip.octets();
                (first == 100 && (64..=127).contains(&second)).then_some(ip)
            })
            .ok_or("Tailscale 尚无可用的本机 IPv4 地址。")?;
        Ok((local, selected))
    }

    fn online_exit(&self) -> Result<IpAddr, &'static str> {
        let (ip, online, peer) = if let Some(exit) = &self.exit_node_status {
            let (ip, peer) = self.resolve_exit_status(exit)?;
            (ip, exit.online, peer)
        } else {
            let mut selected = self.peers().filter(|peer| peer.exit_node);
            let peer = selected
                .next()
                .ok_or("请先在 Tailscale 页面应用一个在线出口。")?;
            if selected.next().is_some() {
                return Err(UNCONFIRMED_EXIT);
            }
            (
                preferred_ip(peer.ips()).ok_or(UNCONFIRMED_EXIT)?,
                None,
                Some(peer),
            )
        };
        let peer_online = peer.and_then(|peer| peer.online);
        if online == Some(false) || peer_online == Some(false) {
            return Err("当前 Tailscale 出口不在线。");
        }
        if online.or(peer_online) != Some(true)
            || peer.and_then(|peer| peer.exit_node_option) == Some(false)
        {
            return Err(UNCONFIRMED_EXIT);
        }
        Ok(ip)
    }

    fn resolve_exit_status(
        &self,
        exit: &CliExit,
    ) -> Result<(IpAddr, Option<&CliPeer>), &'static str> {
        let id = exit.id.as_deref().filter(|id| !id.is_empty());
        let exit_ips: Vec<_> = exit.ips().collect();
        let mut ip = preferred_ip(exit_ips.iter().copied());
        let mut matched = None;
        for peer in self.peers() {
            let peer_id = peer.id.as_deref().filter(|id| !id.is_empty());
            let same_id = id.zip(peer_id).map(|(id, peer_id)| id == peer_id);
            let shared_ip = preferred_ip(peer.ips().filter(|ip| exit_ips.contains(ip)));
            if same_id == Some(true) || shared_ip.is_some() {
                let peer_ip = preferred_ip(peer.ips());
                if matched.is_some()
                    || same_id == Some(false)
                    || (!exit_ips.is_empty() && peer_ip.is_some() && shared_ip.is_none())
                {
                    return Err(UNCONFIRMED_EXIT);
                }
                matched = Some(peer);
                ip = shared_ip.or(peer_ip).or(ip);
            } else if peer.exit_node {
                return Err(UNCONFIRMED_EXIT);
            }
        }
        Ok((ip.ok_or(UNCONFIRMED_EXIT)?, matched))
    }
}

impl CliPeer {
    fn ips(&self) -> impl Iterator<Item = IpAddr> + '_ {
        parse_ips(self.tailscale_ips.as_deref())
    }

    fn exit(&self) -> Option<Exit> {
        let ip = preferred_ip(self.ips())?.to_string();
        let name = self
            .host_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .or_else(|| {
                self.dns_name
                    .as_deref()
                    .map(|name| name.trim().trim_end_matches('.'))
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or(&ip)
            .to_owned();
        Some(Exit {
            name,
            ip,
            online: self.online.unwrap_or(false),
        })
    }
}

impl From<CliStatus> for TailscaleStatus {
    fn from(status: CliStatus) -> Self {
        let connected = status.backend_state == BackendState::Running;
        let mut ips: Vec<_> = parse_ips(status.tailscale_ips.as_deref())
            .map(|ip| ip.to_string())
            .collect();
        if ips.is_empty() {
            ips.extend(
                status
                    .local
                    .iter()
                    .flat_map(CliPeer::ips)
                    .map(|ip| ip.to_string()),
            );
        }
        let mut exits: Vec<_> = status
            .peers()
            .filter(|peer| peer.exit_node_option == Some(true))
            .filter_map(CliPeer::exit)
            .collect();
        exits.sort_by(|left, right| (&left.name, &left.ip).cmp(&(&right.name, &right.ip)));

        Self {
            state: if connected {
                State::Connected
            } else {
                State::Disconnected
            },
            ips,
            exits,
            current_exit: status.current_exit().map(|ip| ip.to_string()),
            message: (!connected).then(|| "Tailscale 尚未连接。".to_owned()),
        }
    }
}

fn parse_ips(ips: Option<&[String]>) -> impl Iterator<Item = IpAddr> + '_ {
    ips.unwrap_or_default()
        .iter()
        .filter_map(|ip| ip.parse().ok())
}

fn preferred_ip(ips: impl Iterator<Item = IpAddr>) -> Option<IpAddr> {
    ips.min_by_key(IpAddr::is_ipv6)
}

fn host_ip(address: &str) -> Option<IpAddr> {
    let Some((host, prefix)) = address.split_once('/') else {
        return address.parse().ok();
    };
    let ip: IpAddr = host.parse().ok()?;
    let host_prefix = if ip.is_ipv4() { "32" } else { "128" };
    (prefix == host_prefix).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[cfg(unix)]
    mod cli;
    mod gateway;

    const PEER_STATUS: &[u8] = br#"{
        "BackendState": "Running",
        "TailscaleIPs": ["100.64.0.1", "fd7a:115c:a1e0::1"],
        "ExitNodeStatus": {"ID": "offline-id", "Online": false},
        "Peer": {
            "key:online": {
                "ID": "online-id", "HostName": "online-exit", "ExitNodeOption": true,
                "Online": true, "TailscaleIPs": ["fd7a:115c:a1e0::2", "100.64.0.2"]
            },
            "key:offline": {
                "ID": "offline-id", "DNSName": "offline.test.invalid.", "ExitNodeOption": true,
                "Online": false, "TailscaleIPs": ["fd7a:115c:a1e0::3"]
            },
            "key:ordinary": {"Online": true, "TailscaleIPs": ["100.64.0.4"]},
            "key:no-address": {"Online": true, "ExitNodeOption": true, "TailscaleIPs": ["invalid"]}
        }
    }"#;

    fn view(output: &[u8]) -> Value {
        serde_json::to_value(TailscaleStatus::from(CliStatus::parse(output).unwrap())).unwrap()
    }

    #[test]
    fn lists_eligible_peers_and_keeps_the_offline_selection() {
        assert_eq!(
            view(PEER_STATUS),
            json!({
                "state": "connected",
                "ips": ["100.64.0.1", "fd7a:115c:a1e0::1"],
                "exits": [
                    {"name": "offline.test.invalid", "ip": "fd7a:115c:a1e0::3", "online": false},
                    {"name": "online-exit", "ip": "100.64.0.2", "online": true}
                ],
                "currentExit": "fd7a:115c:a1e0::3",
                "message": null
            })
        );
    }

    #[test]
    fn accepts_only_literal_addresses_of_online_eligible_peers() {
        let status = CliStatus::parse(PEER_STATUS).unwrap();
        let ipv4 = status.validate_exit("100.64.0.2").unwrap();
        let ipv6 = status.validate_exit("fd7a:115c:a1e0:0:0:0:0:2").unwrap();
        assert_eq!(exit_flag(Some(ipv4)), "--exit-node=100.64.0.2");
        assert_eq!(exit_flag(Some(ipv6)), "--exit-node=fd7a:115c:a1e0::2");
        for rejected in [
            "",
            "auto:any",
            "100.64.0.2 --advertise-exit-node",
            "fd7a:115c:a1e0::3",
            "100.64.0.4",
            "100.64.0.1",
            "100.64.0.99",
        ] {
            assert!(status.validate_exit(rejected).is_err(), "{rejected}");
        }
    }

    #[test]
    fn reads_selected_host_prefixes_when_the_peer_is_absent() {
        let status = view(br#"{
            "BackendState": "Running",
            "ExitNodeStatus": {
                "ID": "absent-id", "TailscaleIPs": ["100.64.0.0/24", "fd7a:115c:a1e0::9/128", "100.64.0.9/32"]
            },
            "Peer": null
        }"#);
        assert_eq!(status["currentExit"], "100.64.0.9");
        assert_eq!(status["exits"], json!([]));
    }

    #[test]
    fn reads_selection_from_the_peer_flag() {
        let status = view(br#"{
            "BackendState": "Running",
            "Peer": {
                "key:selected": {"ExitNode": true, "ExitNodeOption": true, "TailscaleIPs": ["100.64.0.8"]}
            }
        }"#);
        assert_eq!(status["currentExit"], "100.64.0.8");
        assert_eq!(status["exits"][0]["name"], "100.64.0.8");
    }

    #[test]
    fn reports_default_exit_and_falls_back_to_self_ips() {
        let status = view(
            br#"{
            "BackendState": "Running", "TailscaleIPs": null,
            "Self": {"TailscaleIPs": ["100.64.0.1"]},
            "Peer": null, "ExitNodeStatus": null
        }"#,
        );
        assert_eq!(status["ips"], json!(["100.64.0.1"]));
        assert_eq!(status["currentExit"], Value::Null);
        assert_eq!(status["exits"], json!([]));
        assert_eq!(exit_flag(None), "--exit-node=");
    }

    #[test]
    fn maps_disconnected_states_and_rejects_stale_peers() {
        for backend_state in [
            "NoState",
            "Stopped",
            "Starting",
            "NeedsLogin",
            "NeedsMachineAuth",
        ] {
            let raw = json!({
                "BackendState": backend_state,
                "AuthURL": "https://test.invalid/private",
                "Peer": {
                    "key:stale": {"ExitNodeOption": true, "Online": true, "TailscaleIPs": ["100.64.0.2"]}
                }
            });
            let status = CliStatus::parse(raw.to_string().as_bytes()).unwrap();
            assert!(status.validate_exit("100.64.0.2").is_err());
            assert_eq!(status.gateway_exit(), Err("请先连接 Tailscale。"));
            let status = serde_json::to_value(TailscaleStatus::from(status)).unwrap();
            assert_eq!(status["state"], "disconnected");
            assert_eq!(status["message"], "Tailscale 尚未连接。");
        }
    }

    #[test]
    fn maps_cli_errors_without_exposing_diagnostics() {
        let errors = [
            (
                io::Error::new(io::ErrorKind::NotFound, "private").into(),
                "missing",
            ),
            (
                io::Error::new(io::ErrorKind::PermissionDenied, "private").into(),
                "unavailable",
            ),
            (CliError::TimedOut, "unavailable"),
            (CliError::CommandFailed, "unavailable"),
            (CliStatus::parse(b"private").err().unwrap(), "unavailable"),
            (
                CliStatus::parse(br#"{"BackendState":"unknown"}"#)
                    .err()
                    .unwrap(),
                "unavailable",
            ),
            (
                CliStatus::parse(
                    br#"{"BackendState":"InUseOtherUser","AuthURL":"https://test.invalid/private"}"#,
                )
                .err()
                .unwrap(),
                "unavailable",
            ),
            (CliStatus::parse(b"{}").err().unwrap(), "unavailable"),
        ];
        for (error, state) in errors {
            let status = serde_json::to_value(TailscaleStatus::from(error)).unwrap();
            assert_eq!(status["state"], state);
            assert_eq!(status["ips"], json!([]));
            assert_eq!(status["exits"], json!([]));
            assert_eq!(status["currentExit"], Value::Null);
            assert!(!status["message"].as_str().unwrap().contains("private"));
        }
    }
}
