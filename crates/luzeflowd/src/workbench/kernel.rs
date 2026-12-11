use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use serde_yaml_ng::Value;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

mod tun;
use tun::TunSession;

const VALIDATE_TIMEOUT: Duration = Duration::from_secs(20);
const START_TIMEOUT: Duration = Duration::from_secs(15);
const STOP_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const RELOAD_TIMEOUT: Duration = Duration::from_secs(20);
const READY_INTERVAL: Duration = Duration::from_millis(100);
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MAX_LOG_ENTRIES: usize = 256;
const MAX_LOG_LINE_BYTES: usize = 2048;

#[derive(Clone, Serialize)]
pub(super) struct ProxyGroup {
    pub name: String,
    pub kind: String,
    pub selected: Option<String>,
    pub options: Vec<String>,
    pub selectable: bool,
}

#[derive(Clone, Serialize)]
pub(super) struct LogEntry {
    pub id: u64,
    pub time: u64,
    pub level: String,
    pub message: String,
}

pub(super) struct Kernel {
    binary: PathBuf,
    directory: PathBuf,
    client: Client,
    running: Option<RunningKernel>,
    logs: Arc<Mutex<LogBuffer>>,
}

struct RunningKernel {
    child: Child,
    supervised: bool,
    controller: Url,
    ports: Ports,
    secret: Arc<str>,
    tun: Option<TunSession>,
}

#[derive(Clone, Copy)]
struct Ports {
    mixed: u16,
    controller: u16,
}

impl Kernel {
    pub(super) fn new(binary: PathBuf, directory: PathBuf) -> Result<Self, String> {
        let binary = std::path::absolute(binary)
            .map_err(|_| "Could not resolve the Clash Meta executable path".to_owned())?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)
            .map_err(|_| "Could not create the Clash Meta working directory".to_owned())?;
        let metadata = fs::symlink_metadata(&directory)
            .map_err(|_| "Could not inspect the Clash Meta working directory".to_owned())?;
        if !metadata.is_dir() {
            return Err("Clash Meta requires a private working directory".to_owned());
        }
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
            .map_err(|_| "Could not secure the Clash Meta working directory".to_owned())?;
        let directory = fs::canonicalize(&directory)
            .map_err(|_| "Could not resolve the Clash Meta working directory".to_owned())?;
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(1))
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| "Could not create the Clash Meta controller client".to_owned())?;
        Ok(Self {
            binary,
            directory,
            client,
            running: None,
            logs: Arc::default(),
        })
    }

    pub(super) async fn validate(&self, yaml: &str) -> Result<(), String> {
        let config = TemporaryConfig::new(&self.directory, yaml)?;
        let mut child = self
            .command(Command::new(&self.binary), &config)
            .arg("-t")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| spawn_error("validator", error))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Could not read Clash Meta validation output".to_owned())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "Could not read Clash Meta validation output".to_owned())?;
        let result = timeout(VALIDATE_TIMEOUT, async {
            tokio::join!(
                child.wait(),
                read_validation_issue(stdout),
                read_validation_issue(stderr)
            )
        })
        .await;
        match result {
            Ok((Ok(status), _, _)) if status.success() => Ok(()),
            Ok((Ok(status), stdout_issue, stderr_issue)) => Err(stdout_issue
                .or(stderr_issue)
                .unwrap_or_else(|| format!("Clash Meta rejected the configuration ({status})"))),
            Ok((Err(_), _, _)) => Err("Could not read the Clash Meta validation result".to_owned()),
            Err(_) => {
                terminate(&mut child).await?;
                Err("Clash Meta configuration validation timed out".to_owned())
            }
        }
    }

    pub(super) async fn start(
        &mut self,
        yaml: &str,
        mixed_port: u16,
        controller_port: u16,
    ) -> Result<(), String> {
        let ports = Ports {
            mixed: mixed_port,
            controller: controller_port,
        };
        let (command, supervised) = process_command(&self.binary)?;
        self.start_process(yaml, ports, command, supervised, None)
            .await
    }

    pub(super) async fn start_tun(
        &mut self,
        yaml: &str,
        mixed_port: u16,
        controller_port: u16,
        tunnel: &super::access::Tunnel,
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsFd;

            let binary = tun::installed_binary()?;
            tun::verify_device(tunnel.fd.as_fd(), &tunnel.device)?;
            let (mut command, supervised) = process_command(binary)?;
            let session = TunSession::inherit(
                &mut command,
                tunnel.fd.as_fd(),
                &tunnel.device,
                &tunnel.uplink,
                tunnel.ipv6,
            )?;
            let ports = Ports {
                mixed: mixed_port,
                controller: controller_port,
            };
            self.start_process(yaml, ports, command, supervised, Some(session))
                .await
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (yaml, mixed_port, controller_port, tunnel);
            Err("External TUN descriptors require macOS".to_owned())
        }
    }

    async fn start_process(
        &mut self,
        yaml: &str,
        ports: Ports,
        command: Command,
        supervised: bool,
        tun: Option<TunSession>,
    ) -> Result<(), String> {
        if self.is_running() {
            return Err("Clash Meta is already running".to_owned());
        }
        if self.running.is_some() {
            return Err("Could not determine the status of the Clash Meta process".to_owned());
        }

        let secret: Arc<str> = Arc::from(Uuid::new_v4().simple().to_string());
        let yaml = runtime_yaml(yaml, ports, &secret, false, tun.as_ref())?;
        let config = TemporaryConfig::new(&self.directory, &yaml)?;
        let controller = Url::parse(&format!("http://{}/", ports.controller_address()))
            .map_err(|_| "Invalid Clash Meta controller address".to_owned())?;
        ports.preflight()?;

        let mut command = self.command(command, &config);
        if tun.is_some() {
            command.env("SKIP_SYSTEM_IPV6_CHECK", "true");
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| spawn_error("process", error))?;
        drop(command);
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(capture_logs(
                stdout,
                self.logs.clone(),
                secret.clone(),
                "info",
            ));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(capture_logs(
                stderr,
                self.logs.clone(),
                secret.clone(),
                "error",
            ));
        }
        let mut running = RunningKernel {
            child,
            supervised,
            controller,
            ports,
            secret,
            tun,
        };
        let ready = timeout(START_TIMEOUT, running.wait_until_ready(&self.client))
            .await
            .unwrap_or_else(|_| {
                Err(if running.tun.is_some() {
                    "Clash Meta did not confirm the external TUN, controller and mixed listener in time"
                } else {
                    "Clash Meta controller and mixed listener did not become ready in time"
                }.to_owned())
            });
        if let Err(error) = ready {
            self.record("error", error.clone());
            if let Err(stop_error) = running.stop().await {
                self.running = Some(running);
                return Err(format!("{error}. {stop_error}"));
            }
            return Err(error);
        }
        self.running = Some(running);
        Ok(())
    }

    pub(super) async fn reload(&mut self, yaml: &str) -> Result<(), String> {
        if !self.is_running() {
            return Err("Clash Meta is stopped".to_owned());
        }
        let running = self.active()?;
        let yaml = runtime_yaml(
            yaml,
            running.ports,
            &running.secret,
            true,
            running.tun.as_ref(),
        )?;
        if running.tun.is_some() && !self.tun_ready().await {
            return Err(
                "Clash Meta lost its external TUN. A restart is required before reload".into(),
            );
        }
        let mut url = running.endpoint("/configs");
        url.query_pairs_mut().append_pair("force", "true");
        let response = running
            .request(&self.client, Method::PUT, url)
            .timeout(RELOAD_TIMEOUT)
            .json(&json!({ "payload": yaml }))
            .send()
            .await
            .map_err(|error| {
                if error.is_timeout() {
                    "Clash Meta reload timed out. The configuration may still be applying."
                } else {
                    "Could not receive the Clash Meta reload result"
                }
                .to_owned()
            })?;
        require_status(&response, StatusCode::NO_CONTENT, "reload configuration")?;
        if running.tun.is_some() && !self.tun_ready().await {
            return Err("Clash Meta did not confirm its external TUN after reload".into());
        }
        Ok(())
    }

    pub(super) async fn stop(&mut self) -> Result<(), String> {
        if let Some(running) = self.running.as_mut() {
            running.stop().await?;
            self.running = None;
            self.record("info", "Clash Meta stopped".to_owned());
        }
        Ok(())
    }

    pub(super) async fn listeners_ready(&self) -> bool {
        match &self.running {
            Some(running) => running.listener_config(&self.client).await.is_some(),
            None => false,
        }
    }

    pub(super) async fn tun_ready(&self) -> bool {
        let Some(running) = &self.running else {
            return false;
        };
        let Some(tun) = &running.tun else {
            return false;
        };
        running
            .listener_config(&self.client)
            .await
            .is_some_and(|config| tun.matches(&config))
    }

    pub(super) fn is_running(&mut self) -> bool {
        let Some(running) = self.running.as_mut() else {
            return false;
        };
        match running.child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                self.running = None;
                self.record(
                    "error",
                    format!("Clash Meta exited unexpectedly ({status})"),
                );
                false
            }
            Err(_) => {
                self.record("error", "Could not check the Clash Meta process".to_owned());
                false
            }
        }
    }

    pub(super) async fn groups(&self) -> Result<Vec<ProxyGroup>, String> {
        let Some(running) = &self.running else {
            return Ok(Vec::new());
        };
        let request = running.request(&self.client, Method::GET, running.endpoint("/proxies"));
        let response: Proxies = read_json(request, "read proxy groups").await?;
        Ok(response.into_groups())
    }

    pub(super) async fn select(&self, group: &str, node: &str) -> Result<(), String> {
        let running = self.active()?;
        let url = proxy_url(running.endpoint("/proxies"), group)?;
        let request = running.request(&self.client, Method::GET, url.clone());
        let details: ProxyDetails = read_json(request, "read the selected proxy group").await?;
        if details.name.as_deref() != Some(group) || details.kind != "Selector" {
            return Err("This proxy group cannot be selected manually".to_owned());
        }
        if !details
            .all
            .is_some_and(|options| options.iter().any(|option| option == node))
        {
            return Err("The node is not an option in this proxy group".to_owned());
        }
        let response = running
            .request(&self.client, Method::PUT, url)
            .json(&json!({ "name": node }))
            .send()
            .await
            .map_err(|_| "Could not receive the Clash Meta selection result".to_owned())?;
        require_status(&response, StatusCode::NO_CONTENT, "select a proxy")
    }

    pub(super) fn logs(&self) -> Vec<LogEntry> {
        self.logs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entries
            .iter()
            .cloned()
            .collect()
    }

    fn active(&self) -> Result<&RunningKernel, String> {
        self.running
            .as_ref()
            .ok_or_else(|| "Clash Meta is stopped".to_owned())
    }

    fn command(&self, mut command: Command, config: &TemporaryConfig) -> Command {
        command
            .env_clear()
            .current_dir(&self.directory)
            .arg("-d")
            .arg(&self.directory)
            .arg("-f")
            .arg(&config.0);
        command
    }

    fn record(&self, level: &str, message: String) {
        record_log(&self.logs, level, message);
    }
}

fn process_command(binary: &Path) -> Result<(Command, bool), String> {
    #[cfg(target_os = "macos")]
    {
        let executable = std::env::current_exe()
            .map_err(|_| "Could not resolve the kernel supervisor executable".to_owned())?;
        if executable.file_name() == Some("luzeflowd".as_ref()) {
            let mut command = Command::new(executable);
            command
                .arg("--supervise-kernel")
                .arg(binary)
                .process_group(0)
                .stdin(Stdio::piped())
                .kill_on_drop(false);
            return Ok((command, true));
        }
    }
    let mut command = Command::new(binary);
    command.stdin(Stdio::null()).kill_on_drop(true);
    Ok((command, false))
}

impl Ports {
    fn controller_address(self) -> String {
        format!("{}:{}", Ipv4Addr::LOCALHOST, self.controller)
    }

    fn preflight(self) -> Result<(), String> {
        if self.mixed == 0 || self.controller == 0 || self.mixed == self.controller {
            return Err(
                "Clash Meta requires distinct, nonzero controller and mixed ports".to_owned(),
            );
        }
        let _controller = TcpListener::bind((Ipv4Addr::LOCALHOST, self.controller))
            .map_err(|error| bind_error("controller", self.controller, error))?;
        let _mixed_tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, self.mixed))
            .map_err(|error| bind_error("mixed TCP", self.mixed, error))?;
        let _mixed_udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, self.mixed))
            .map_err(|error| bind_error("mixed UDP", self.mixed, error))?;
        Ok(())
    }
}

impl RunningKernel {
    async fn stop(&mut self) -> Result<(), String> {
        if self.supervised {
            drop(self.child.stdin.take());
            match timeout(STOP_TIMEOUT, self.child.wait()).await {
                Ok(Ok(_)) => return Ok(()),
                Ok(Err(_)) => return Err("Could not reap the Clash Meta supervisor".into()),
                Err(_) =>
                {
                    #[cfg(target_os = "macos")]
                    if let Some(pid) = self.child.id() {
                        let result = unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
                        if result == -1
                            && io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
                        {
                            return Err(
                                "Could not terminate the Clash Meta supervisor process group"
                                    .into(),
                            );
                        }
                    }
                }
            }
        }
        terminate(&mut self.child).await
    }

    fn endpoint(&self, path: &str) -> Url {
        let mut url = self.controller.clone();
        url.set_path(path);
        url
    }

    fn request(&self, client: &Client, method: Method, url: Url) -> RequestBuilder {
        client
            .request(method, url)
            .bearer_auth(self.secret.as_ref())
    }

    async fn wait_until_ready(&mut self, client: &Client) -> Result<(), String> {
        loop {
            self.check_starting_process()?;
            if let Some(config) = self.listener_config(client).await {
                if self.tun.as_ref().map_or(true, |tun| tun.matches(&config)) {
                    return self.check_starting_process();
                }
            }
            sleep(READY_INTERVAL).await;
        }
    }

    fn check_starting_process(&mut self) -> Result<(), String> {
        match self.child.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(status)) => Err(format!("Clash Meta exited during startup ({status})")),
            Err(_) => Err("Could not check the Clash Meta process during startup".to_owned()),
        }
    }

    async fn listener_config(&self, client: &Client) -> Option<ActiveConfig> {
        let version_url = self.endpoint("/version");
        if !client
            .get(version_url.clone())
            .send()
            .await
            .is_ok_and(|response| response.status() == StatusCode::UNAUTHORIZED)
        {
            return None;
        }
        let request = self.request(client, Method::GET, version_url);
        let version = read_json::<Version>(request, "read version").await.ok()?;
        if !version.meta || version.version.is_empty() {
            return None;
        }
        let request = self.request(client, Method::GET, self.endpoint("/configs"));
        let config: ActiveConfig = read_json(request, "read active configuration").await.ok()?;
        if config.mixed_port != self.ports.mixed {
            return None;
        }
        timeout(
            READY_INTERVAL,
            TcpStream::connect((Ipv4Addr::LOCALHOST, self.ports.mixed)),
        )
        .await
        .ok()?
        .ok()?;
        Some(config)
    }
}

#[derive(Deserialize)]
struct Version {
    meta: bool,
    version: String,
}

#[derive(Deserialize)]
struct ActiveConfig {
    #[serde(rename = "mixed-port")]
    mixed_port: u16,
    #[serde(rename = "interface-name", default)]
    interface: String,
    #[serde(default)]
    tun: serde_json::Value,
}

fn runtime_yaml(
    yaml: &str,
    ports: Ports,
    secret: &str,
    reloading: bool,
    tun: Option<&TunSession>,
) -> Result<String, String> {
    let mut config: Value = serde_yaml_ng::from_str(yaml)
        .map_err(|_| "Clash Meta runtime configuration must be valid YAML".to_owned())?;
    tun::expand_merges(&mut config)?;
    let mapping = config
        .as_mapping_mut()
        .ok_or("Clash Meta runtime configuration must be a YAML mapping")?;
    mapping.shift_remove("tun");
    mapping.shift_remove("listeners");
    if let Some(tun) = tun {
        tun.apply(mapping)?;
    }
    let mixed = Value::from(ports.mixed);
    let controller = Value::from(ports.controller_address());
    if reloading
        && (mapping
            .get("mixed-port")
            .is_some_and(|value| value != &mixed)
            || mapping
                .get("external-controller")
                .is_some_and(|value| value != &controller))
    {
        return Err("Changing Clash Meta listener ports requires a restart".to_owned());
    }
    mapping.insert(Value::from("mixed-port"), mixed);
    mapping.insert(Value::from("external-controller"), controller);
    mapping.insert(Value::from("allow-lan"), Value::Bool(false));
    mapping.insert(Value::from("secret"), Value::from(secret));
    serde_yaml_ng::to_string(mapping)
        .map_err(|_| "Could not serialize the Clash Meta runtime configuration".to_owned())
}

struct TemporaryConfig(PathBuf);

impl TemporaryConfig {
    fn new(directory: &Path, yaml: &str) -> Result<Self, String> {
        let path = directory.join(format!("config-{}.yaml", Uuid::new_v4().simple()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| "Could not create the private Clash Meta configuration".to_owned())?;
        let config = Self(path);
        file.write_all(yaml.as_bytes())
            .map_err(|_| "Could not write the private Clash Meta configuration".to_owned())?;
        Ok(config)
    }
}

impl Drop for TemporaryConfig {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn terminate(child: &mut Child) -> Result<(), String> {
    if child.try_wait().ok().flatten().is_some() {
        return Ok(());
    }
    child
        .start_kill()
        .map_err(|_| "Could not terminate the Clash Meta process".to_owned())?;
    match timeout(STOP_TIMEOUT, child.wait()).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(_)) => Err("Could not reap the Clash Meta process".to_owned()),
        Err(_) => Err("Timed out waiting for the Clash Meta process to exit".to_owned()),
    }
}

fn bind_error(listener: &str, port: u16, error: io::Error) -> String {
    if error.kind() == io::ErrorKind::AddrInUse {
        format!("Clash Meta {listener} port {port} is already in use")
    } else {
        format!(
            "Clash Meta {listener} port {port} is unavailable ({})",
            error.kind()
        )
    }
}

fn spawn_error(operation: &str, error: io::Error) -> String {
    format!(
        "Could not start the Clash Meta {operation} ({})",
        error.kind()
    )
}

fn require_status(
    response: &Response,
    expected: StatusCode,
    operation: &str,
) -> Result<(), String> {
    if response.status() == expected {
        Ok(())
    } else {
        Err(format!(
            "Clash Meta could not {operation} (HTTP {})",
            response.status().as_u16()
        ))
    }
}

async fn read_json<T: DeserializeOwned>(
    request: RequestBuilder,
    operation: &str,
) -> Result<T, String> {
    let response_error = || format!("Could not {operation} through the Clash Meta controller");
    let mut response = request.send().await.map_err(|_| response_error())?;
    require_status(&response, StatusCode::OK, operation)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| response_error())? {
        if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
            return Err("Clash Meta controller response exceeded the size limit".to_owned());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| response_error())
}

#[derive(Deserialize)]
struct Proxies {
    proxies: BTreeMap<String, ProxyDetails>,
}

#[derive(Deserialize)]
struct ProxyDetails {
    name: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    now: Option<String>,
    all: Option<Vec<String>>,
}

impl Proxies {
    fn into_groups(self) -> Vec<ProxyGroup> {
        self.proxies
            .into_iter()
            .filter_map(|(name, proxy)| {
                Some(ProxyGroup {
                    name,
                    selectable: proxy.kind == "Selector",
                    kind: proxy.kind,
                    selected: proxy.now.filter(|node| !node.is_empty()),
                    options: proxy.all?,
                })
            })
            .collect()
    }
}

fn proxy_url(mut url: Url, group: &str) -> Result<Url, String> {
    match group {
        "" => return Err("Invalid Clash Meta proxy group name".to_owned()),
        "." => url.set_path("/proxies/%252e"),
        ".." => url.set_path("/proxies/%252e%252e"),
        _ => {
            let mut path = String::from("/proxies/");
            for byte in group.bytes() {
                write!(path, "%{byte:02X}").expect("writing to a String succeeds");
            }
            url.set_path(&path);
        }
    }
    Ok(url)
}

#[derive(Default)]
struct LogBuffer {
    last_id: u64,
    entries: VecDeque<LogEntry>,
}

fn record_log(logs: &Mutex<LogBuffer>, level: &str, message: String) {
    let mut logs = logs.lock().unwrap_or_else(|error| error.into_inner());
    let Some(id) = logs.last_id.checked_add(1) else {
        return;
    };
    logs.last_id = id;
    if logs.entries.len() == MAX_LOG_ENTRIES {
        logs.entries.pop_front();
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    logs.entries.push_back(LogEntry {
        id,
        time,
        level: level.to_owned(),
        message,
    });
}

async fn capture_logs(
    pipe: impl AsyncRead + Unpin,
    logs: Arc<Mutex<LogBuffer>>,
    secret: Arc<str>,
    fallback_level: &str,
) {
    read_lines(pipe, |line, oversized| {
        if oversized {
            record_log(
                &logs,
                fallback_level,
                "Clash Meta output exceeded the line limit".to_owned(),
            );
        } else if let Some((level, message)) =
            parse_log(&String::from_utf8_lossy(line), &secret, fallback_level)
        {
            record_log(&logs, level, message);
        }
    })
    .await;
}

async fn read_lines(mut pipe: impl AsyncRead + Unpin, mut handle: impl FnMut(&[u8], bool)) {
    let mut buffer = [0; 4096];
    let mut line = Vec::with_capacity(MAX_LOG_LINE_BYTES);
    let mut oversized = false;
    while let Ok(count) = pipe.read(&mut buffer).await {
        if count == 0 {
            break;
        }
        for piece in buffer[..count].split_inclusive(|byte| *byte == b'\n') {
            let end = piece.ends_with(b"\n");
            let content = piece.strip_suffix(b"\n").unwrap_or(piece);
            oversized |= content.len() > MAX_LOG_LINE_BYTES - line.len();
            if !oversized {
                line.extend_from_slice(content);
            }
            if end {
                handle(&line, oversized);
                line.clear();
                oversized = false;
            }
        }
    }
    if oversized || !line.is_empty() {
        handle(&line, oversized);
    }
}

async fn read_validation_issue(pipe: impl AsyncRead + Unpin) -> Option<String> {
    let mut issue = None;
    read_lines(pipe, |line, oversized| {
        if issue.is_none() && !oversized {
            issue = std::str::from_utf8(line).ok().and_then(validation_issue);
        }
    })
    .await;
    issue
}

fn validation_issue(line: &str) -> Option<String> {
    let (level, message) = log_fields(line.trim())?;
    if !matches!(level, "error" | "fatal") {
        return None;
    }
    let message = message.trim_start_matches('"');
    let message = message
        .strip_prefix("Parse config error: ")
        .unwrap_or(message);
    if message.trim_end_matches('"') == "default nameserver should be pure IP" {
        return Some("引导 DNS 的服务器地址需要使用 IP，也可以填写 system。".into());
    }
    if message.starts_with("DNS ResoverRule invalid domain:") {
        return Some("DNS 域名策略中有无效的匹配条件，请检查域名格式。".into());
    }
    if let Some((index, reason)) = message
        .strip_prefix("DNS NameServer[")
        .and_then(|detail| detail.split_once("] "))
    {
        let number = index.parse::<usize>().ok()?.checked_add(1)?;
        if reason.starts_with("format error:") || reason.starts_with("unsupport scheme:") {
            return Some(format!(
                "DNS 服务器列表的第 {number} 项地址或协议无效，请检查各组地址。"
            ));
        }
    }
    let (index, detail) = message.strip_prefix("rules[")?.split_once("] [")?;
    let (_, reason) = detail.rsplit_once("] error: ")?;
    let number = index.parse::<usize>().ok()?.checked_add(1)?;
    let summary = if reason.starts_with("unsupported rule type: ") {
        " because its type is unsupported"
    } else if reason.starts_with("proxy [") && reason.ends_with(r#"] not found""#) {
        " because its target proxy does not exist"
    } else if reason == r#"format invalid""# {
        " because its format is invalid"
    } else {
        ""
    };
    Some(format!("Clash Meta rejected rule {number}{summary}"))
}

fn log_fields(line: &str) -> Option<(&str, &str)> {
    let (_, fields) = line.strip_prefix("time=")?.split_once(" level=")?;
    fields.split_once(" msg=")
}

fn parse_log<'a>(line: &str, secret: &str, fallback: &'a str) -> Option<(&'a str, String)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let Some((level, message)) = log_fields(line) else {
        return Some((
            fallback,
            "Clash Meta emitted unstructured output".to_owned(),
        ));
    };
    let level = match level {
        "trace" | "debug" => "debug",
        "info" => "info",
        "warning" | "warn" => "warning",
        "error" | "fatal" | "panic" => "error",
        _ => fallback,
    };
    let message = serde_json::from_str::<String>(message).unwrap_or_else(|_| message.to_owned());
    Some((level, sanitize_log(&message, secret)))
}

fn sanitize_log(message: &str, secret: &str) -> String {
    let lower = message.to_ascii_lowercase();
    let sensitive = [
        "%2f",
        "%3a",
        "auth:",
        "auth=",
        "authorization",
        "bearer ",
        "password",
        "passwd",
        "secret",
        "token",
        "credential",
        "private-key",
        "private key",
        "api-key",
        "api_key",
        "apikey",
        "cookie",
        "psk",
        "uuid",
        "parse config",
        "configuration error",
        "rules[",
        "yaml:",
        "yaml.",
    ];
    if message.contains(secret)
        || message.contains(['?', '@', '\\'])
        || message.chars().any(char::is_control)
        || sensitive.iter().any(|pattern| lower.contains(pattern))
        || contains_sensitive_location(message)
    {
        "[redacted]".to_owned()
    } else {
        message.to_owned()
    }
}

fn contains_sensitive_location(message: &str) -> bool {
    message.contains("://")
        || message
            .split(|character: char| {
                character.is_whitespace()
                    || matches!(character, '"' | '\'' | '`' | '(' | ')' | '[' | ']')
                    || matches!(character, '{' | '}' | '<' | '>' | '=' | ',')
            })
            .any(|token| {
                let Some((prefix, path)) = token.split_once('/') else {
                    return false;
                };
                if let Ok(address) = prefix.parse::<IpAddr>() {
                    let max_bits = if address.is_ipv4() { 32 } else { 128 };
                    return !path.parse::<u8>().is_ok_and(|bits| bits <= max_bits);
                }
                match prefix {
                    "" => !path.is_empty(),
                    "." | ".." | "~" => true,
                    _ => {
                        prefix.contains(':')
                            || prefix.trim_end_matches('.').rsplit_once('.').is_some_and(
                                |(host, suffix)| {
                                    !host.is_empty()
                                        && host.bytes().all(|byte| {
                                            byte.is_ascii_alphanumeric()
                                                || matches!(byte, b'.' | b'-' | b'_')
                                        })
                                        && !suffix.is_empty()
                                        && suffix.bytes().all(|byte| byte.is_ascii_alphabetic())
                                },
                            )
                    }
                }
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_levels_and_suppresses_unstructured_output() {
        let line = r#"time="2026-12-11T00:00:00Z" level=warning msg="Provider is offline""#;
        assert_eq!(
            parse_log(line, "generated-value", "info"),
            Some(("warning", "Provider is offline".to_owned()))
        );
        assert_eq!(
            parse_log("panic: raw user configuration", "generated-value", "error"),
            Some(("error", "Clash Meta emitted unstructured output".to_owned()))
        );
        assert_eq!(parse_log(" \r", "generated-value", "info"), None);
    }

    #[test]
    fn redacts_urls_credentials_and_parse_errors() {
        for message in [
            "Provider fetch failed: HTTPS://example.test/sub?id=123",
            "Provider fetch failed: example.test/sub",
            "Provider fetch failed: //example.test/sub",
            "Provider fetch failed: 192.0.2.1/sub",
            "Could not read config file at /Users/customer/Private Files/config.yaml",
            "Could not read provider (path=/private/provider.data)",
            "Encoded URI https%3A%2F%2Fexample.test",
            "Authorization: Bearer value",
            "password: example",
            "Unexpected value generated-value",
            "Parse config error: profile entry with sensitive content",
            "Config fragment\n  auth: value",
        ] {
            let line = format!(
                "time=\"2026-12-11T00:00:00Z\" level=error msg={}",
                serde_json::to_string(message).unwrap()
            );
            assert_eq!(
                parse_log(&line, "generated-value", "info"),
                Some(("error", "[redacted]".to_owned()))
            );
        }
    }

    #[test]
    fn preserves_benign_slashes_in_route_logs_and_provider_labels() {
        for message in [
            "[TCP] 127.0.0.1:50412 --> example.test:443 match Domain(example.test) using 出口 / route[REJECT]",
            "[TCP] 127.0.0.1:50412 --> 192.0.2.1:443 match IPCIDR(192.0.2.0/24) using 出口/route[REJECT]",
            "Start initial provider Primary/Backup",
        ] {
            let line = format!(
                "time=\"2026-12-11T00:00:00Z\" level=info msg={}",
                serde_json::to_string(message).unwrap()
            );
            assert_eq!(
                parse_log(&line, "generated-value", "info"),
                Some(("info", message.to_owned()))
            );
        }
    }

    #[test]
    fn keeps_recent_logs_with_increasing_ids() {
        let logs = Mutex::new(LogBuffer::default());
        for index in 0..=MAX_LOG_ENTRIES {
            record_log(&logs, "info", index.to_string());
        }
        let logs = logs.into_inner().unwrap();
        assert_eq!(logs.entries.len(), MAX_LOG_ENTRIES);
        assert_eq!(logs.entries.front().unwrap().id, 2);
        assert_eq!(logs.entries.back().unwrap().id, MAX_LOG_ENTRIES as u64 + 1);
        assert!(logs.entries.back().unwrap().time > 0);
    }

    #[test]
    fn validation_points_to_dns_fields_without_returning_the_configured_address() {
        let bootstrap = r#"time=fixture level=error msg="default nameserver should be pure IP""#;
        let policy = r#"time=fixture level=fatal msg="Parse config error: DNS ResoverRule invalid domain: private.invalid""#;
        assert_eq!(
            validation_issue(bootstrap).as_deref(),
            Some("引导 DNS 的服务器地址需要使用 IP，也可以填写 system。")
        );
        assert_eq!(
            validation_issue(policy).as_deref(),
            Some("DNS 域名策略中有无效的匹配条件，请检查域名格式。")
        );
    }

    #[test]
    fn validation_exposes_only_a_rule_number_and_fixed_reason() {
        let line = r#"time="2026-12-11T00:00:00Z" level=error msg="rules[2] [DOMAIN,example.invalid,unknown-node] error: proxy [unknown-node] not found""#;
        assert_eq!(
            validation_issue(line).as_deref(),
            Some("Clash Meta rejected rule 3 because its target proxy does not exist")
        );
        assert_eq!(
            parse_log(line, "generated-value", "error"),
            Some(("error", "[redacted]".to_owned()))
        );
        assert_eq!(
            validation_issue(
                r#"time="2026-12-11T00:00:00Z" level=error msg="Proxy initialization failed""#
            ),
            None
        );
    }

    #[test]
    fn keeps_groups_and_marks_only_selectors_selectable() {
        let response: Proxies = serde_json::from_value(json!({
            "proxies": {
                "DIRECT": { "type": "Direct" },
                "Node": { "type": "Shadowsocks" },
                "Auto": { "type": "URLTest", "now": "Node", "all": ["Node"] },
                "Balance": { "type": "LoadBalance", "now": "", "all": [] },
                "Choice": { "type": "Selector", "now": "Node", "all": ["DIRECT", "Node"] },
                "GLOBAL": { "type": "Selector", "now": "DIRECT", "all": ["DIRECT", "Choice"] },
                "Recovery": { "type": "Fallback", "all": ["Node"] }
            }
        }))
        .unwrap();
        let groups = response.into_groups();
        assert_eq!(
            groups
                .iter()
                .map(|group| (group.name.as_str(), group.selectable))
                .collect::<Vec<_>>(),
            [
                ("Auto", false),
                ("Balance", false),
                ("Choice", true),
                ("GLOBAL", true),
                ("Recovery", false)
            ]
        );
        assert_eq!(groups[1].selected, None);
        assert_eq!(groups[2].selected.as_deref(), Some("Node"));
        assert_eq!(groups[2].options, ["DIRECT", "Node"]);
    }

    #[test]
    fn encodes_proxy_names_as_one_path_segment() {
        let url = Url::parse("http://127.0.0.1:9090/proxies").unwrap();
        let target = proxy_url(url.clone(), "组/a%? #").unwrap();
        assert_eq!(target.path(), "/proxies/%E7%BB%84%2F%61%25%3F%20%23");
        assert!(target.query().is_none());
        assert!(target.fragment().is_none());
        assert_eq!(
            proxy_url(url.clone(), "pct%2F").unwrap().path(),
            "/proxies/%70%63%74%25%32%46"
        );
        assert_eq!(proxy_url(url, "..").unwrap().path(), "/proxies/%252e%252e");
    }
}
