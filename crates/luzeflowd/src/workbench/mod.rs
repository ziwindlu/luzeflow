mod access;
mod dns;
mod kernel;
mod network_modes;
mod profile;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{rejection::JsonRejection, DefaultBodyLimit, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::{gateway, http, AppState, ControlPlaneError};
use kernel::{Kernel, LogEntry, ProxyGroup};
use profile::{Overlay, Prepared, ProfileView, Source, MAX_SUBSCRIPTION_BYTES, USER_RULES_KEY};

struct Profile {
    content: String,
    source: Source,
    prepared: Prepared,
}

struct Workbench {
    directory: PathBuf,
    state: AppState,
    kernel: Kernel,
    network: access::Network,
    closing: bool,
    downloader: reqwest::Client,
    profile: Option<Profile>,
    last_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    ImportFile {
        name: String,
        yaml: String,
    },
    ImportUrl {
        url: String,
    },
    Refresh {},
    Start {},
    Stop {},
    SetSystemProxy {
        enabled: bool,
    },
    SetTun {
        enabled: bool,
    },
    SaveRules {
        rules: Vec<String>,
    },
    SaveUserRules {
        rules: Vec<String>,
        #[serde(rename = "expectedRules")]
        expected_rules: Vec<String>,
    },
    ResetRules {},
    SaveDns {
        config: Box<dns::DnsConfig>,
    },
    UseProfileDns {},
    UseCustomDns {},
    SetMode {
        mode: String,
    },
    SelectProxy {
        group: String,
        node: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    profile: Option<ProfileView>,
    running: bool,
    system_proxy: access::Mode,
    tun: access::Mode,
    mixed_port: u16,
    mode: String,
    proxy_count: usize,
    groups: Vec<ProxyGroup>,
    rules: Vec<String>,
    user_rules: Vec<String>,
    subscription_rules: Vec<String>,
    rules_overridden: bool,
    dns: Option<dns::DnsView>,
    logs: Vec<LogEntry>,
    last_error: Option<String>,
}

pub(crate) fn router(
    directory: PathBuf,
    binary: PathBuf,
    token: String,
) -> Result<(Router, gateway::Service, Lifetime), ControlPlaneError> {
    let state = AppState::open(directory.clone())?;
    let service =
        Workbench::new(directory, state.clone(), binary).map_err(ControlPlaneError::Storage)?;
    let service = Arc::new(Mutex::new(service));
    let lifetime = Lifetime(service.clone());
    lifetime.monitor();
    let operations = Router::new()
        .route("/workbench", get(status).post(execute))
        .layer(DefaultBodyLimit::max(MAX_SUBSCRIPTION_BYTES * 6 + 4096))
        .with_state(service);
    let gateway = gateway::Service::new(state.clone());
    let router = http::read_router(state)
        .merge(gateway.router())
        .merge(operations)
        .layer(middleware::from_fn_with_state(
            Arc::new(format!("Bearer {token}")),
            authenticate,
        ));
    Ok((router, gateway, lifetime))
}

pub(crate) struct Lifetime(Arc<Mutex<Workbench>>);

impl Lifetime {
    fn monitor(&self) {
        let service = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let Some(service) = service.upgrade() else {
                    break;
                };
                let mut workbench = service.lock().await;
                if workbench.closing {
                    break;
                }
                workbench.check_network().await;
            }
        });
    }

    pub(crate) async fn shutdown(&self) -> Result<(), std::io::Error> {
        let mut service = self.0.lock().await;
        service.closing = true;
        service.stop().await.map_err(std::io::Error::other)
    }
}

async fn authenticate(
    State(expected): State<Arc<String>>,
    request: Request,
    next: Next,
) -> Response {
    if request
        .headers()
        .get(header::AUTHORIZATION)
        .is_some_and(|presented| presented.as_bytes() == expected.as_bytes())
    {
        next.run(request).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({"message": "桌面会话已失效"})),
        )
            .into_response()
    }
}

type ServiceState = State<Arc<Mutex<Workbench>>>;

async fn status(State(service): ServiceState) -> Json<Snapshot> {
    Json(service.lock().await.snapshot().await)
}

async fn execute(
    State(service): ServiceState,
    action: Result<Json<Action>, JsonRejection>,
) -> Result<Json<Snapshot>, (StatusCode, Json<Value>)> {
    let Json(action) = action.map_err(|error| {
        let status = if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            StatusCode::PAYLOAD_TOO_LARGE
        } else {
            StatusCode::BAD_REQUEST
        };
        (
            status,
            Json(json!({"message": "请求格式无效或超出大小限制"})),
        )
    })?;
    tokio::spawn(async move {
        let mut service = service.lock().await;
        if let Err(error) = service.execute(action).await {
            service.last_error = Some(error.message.clone());
            return Err((
                error.status,
                Json(json!({"code": error.code, "message": error.message})),
            ));
        }
        service.last_error = None;
        Ok(Json(service.snapshot().await))
    })
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"message": "本地控制面未完成此次操作"})),
        )
    })?
}

impl Workbench {
    fn new(directory: PathBuf, state: AppState, binary: PathBuf) -> Result<Self, String> {
        let kernel = Kernel::new(binary, directory.join("kernel"))?;
        let overlay = state.overlay().map_err(storage_error)?;
        let previously_on =
            |key: &str| overlay.get(key).and_then(|mode| mode["enable"].as_bool()) == Some(true);
        let network = access::Network::new(previously_on("system-proxy"), previously_on("tun"));
        let profile = if let Some(content) = state.subscription().map_err(storage_error)? {
            let source = profile::read_source(&directory, &content);
            let prepared = profile::prepare(&content, &overlay)?;
            Some(Profile {
                content,
                source,
                prepared,
            })
        } else {
            None
        };
        let downloader = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent(concat!("Luzeflow/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| "无法启动订阅下载器")?;
        Ok(Self {
            directory,
            state,
            kernel,
            network,
            closing: false,
            downloader,
            profile,
            last_error: None,
        })
    }

    async fn snapshot(&mut self) -> Snapshot {
        self.check_network().await;
        let running = self.kernel.is_running();
        let prepared = self.profile.as_ref().map(|profile| &profile.prepared);
        let mut groups = prepared.map_or_else(Vec::new, |profile| profile.groups.clone());
        if running {
            match self.kernel.groups().await {
                Ok(live_groups) => groups = live_groups,
                Err(error) => self.last_error = Some(error),
            }
        }
        Snapshot {
            profile: self.profile.as_ref().map(|profile| profile.source.view()),
            running,
            system_proxy: self.network.proxy.clone(),
            tun: self.network.tun.clone(),
            mixed_port: prepared.map_or(luzeflow_core::overlay::DEFAULT_MIXED_PORT, |profile| {
                profile.mixed_port
            }),
            mode: prepared.map_or_else(|| "rule".into(), |profile| profile.mode.clone()),
            proxy_count: prepared.map_or(0, |profile| profile.proxy_count),
            groups,
            rules: prepared.map_or_else(Vec::new, |profile| profile.rules.clone()),
            user_rules: prepared.map_or_else(Vec::new, |profile| profile.user_rules.clone()),
            subscription_rules: prepared
                .map_or_else(Vec::new, |profile| profile.subscription_rules.clone()),
            rules_overridden: prepared.is_some_and(|profile| profile.rules_overridden),
            dns: prepared.map(|profile| profile.dns.clone()),
            logs: self.kernel.logs(),
            last_error: self.last_error.clone(),
        }
    }

    async fn execute(&mut self, action: Action) -> Result<(), access::NetworkError> {
        if self.closing {
            return Err("工作台正在退出。".into());
        }
        let result = match action {
            Action::ImportFile { name, yaml } => self.import(yaml, Source::file(&name)).await,
            Action::ImportUrl { url } => {
                let url = subscription_url(&url)?;
                let name = url.host_str().ok_or("订阅地址缺少主机名")?.to_owned();
                let content = self.download(url.clone()).await?;
                self.import(
                    content,
                    Source::Url {
                        name,
                        url: url.into(),
                    },
                )
                .await
            }
            Action::Refresh {} => {
                let source = self.current()?.source.clone();
                let Source::Url { ref url, .. } = source else {
                    return Err("请重新选择本地文件更新订阅".into());
                };
                let content = self.download(subscription_url(url)?).await?;
                self.import(content, source).await
            }
            Action::Start {} => self.start().await,
            Action::Stop {} => self.stop().await,
            Action::SetSystemProxy { enabled } => return self.set_system_proxy(enabled).await,
            Action::SetTun { enabled } => return self.set_tun(enabled).await,
            Action::SaveRules { rules } => {
                validate_rule_lines(&rules)?;
                self.update_overlay("rules", Some(json!(rules))).await
            }
            Action::SaveUserRules {
                rules,
                expected_rules,
            } => {
                if expected_rules != self.current()?.prepared.user_rules {
                    return Err("用户规则已变更，请刷新后重试".into());
                }
                validate_rule_lines(&rules)?;
                let value = (!rules.is_empty()).then(|| json!(rules));
                self.update_overlay(USER_RULES_KEY, value).await
            }
            Action::ResetRules {} => self.update_overlay("rules", None).await,
            Action::SaveDns { config } => {
                self.save_dns(dns::DnsSettings {
                    enabled: true,
                    config: *config,
                })
                .await
            }
            Action::UseProfileDns {} => self.set_dns_source(false).await,
            Action::UseCustomDns {} => self.set_dns_source(true).await,
            Action::SetMode { mode } => {
                profile::validate_mode(&mode)?;
                self.update_overlay("mode", Some(json!(mode))).await
            }
            Action::SelectProxy { group, node } => self.select(group, node).await,
        };
        result.map_err(Into::into)
    }

    fn current(&self) -> Result<&Profile, String> {
        self.profile
            .as_ref()
            .ok_or_else(|| "请先导入 Clash 订阅".into())
    }

    async fn download(&self, url: Url) -> Result<String, String> {
        let mut response = self
            .downloader
            .get(url)
            .send()
            .await
            .map_err(|_| "无法下载订阅，请检查链接和网络连接")?;
        if !response.status().is_success() {
            return Err(format!(
                "订阅服务器返回 HTTP {}",
                response.status().as_u16()
            ));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_SUBSCRIPTION_BYTES as u64)
        {
            return Err("订阅最大支持 8 MiB".into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "订阅下载中断，请重试")?
        {
            if chunk.len() > MAX_SUBSCRIPTION_BYTES - bytes.len() {
                return Err("订阅最大支持 8 MiB".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        String::from_utf8(bytes).map_err(|_| "订阅须使用 UTF-8 编码".into())
    }

    async fn import(&mut self, content: String, source: Source) -> Result<(), String> {
        let overlay = self.state.overlay().map_err(storage_error)?;
        let prepared = profile::prepare(&content, &overlay)?;
        self.apply(&prepared).await?;
        let result = profile::write_source(&self.directory, &content, &source).and_then(|()| {
            self.state
                .import_subscription(&content)
                .map_err(storage_error)
        });
        if let Err(error) = result {
            if let Some(current) = &self.profile {
                let _ = profile::write_source(&self.directory, &current.content, &current.source);
            }
            return Err(self.rollback(error).await);
        }
        self.profile = Some(Profile {
            content,
            source,
            prepared,
        });
        Ok(())
    }

    async fn start(&mut self) -> Result<(), String> {
        if self.kernel.is_running() {
            return Ok(());
        }
        let prepared = &self.profile.as_ref().ok_or("请先导入 Clash 订阅")?.prepared;
        self.kernel
            .start(
                &prepared.yaml,
                prepared.mixed_port,
                prepared.controller_port,
            )
            .await?;
        if let Err(error) = restore_selections(&self.kernel, prepared).await {
            let _ = self.kernel.stop().await;
            return Err(error);
        }
        Ok(())
    }

    async fn update_overlay(&mut self, key: &str, value: Option<Value>) -> Result<(), String> {
        let mut overlay = self.state.overlay().map_err(storage_error)?;
        match value {
            Some(value) => {
                overlay.insert(key.into(), value);
            }
            None => {
                overlay.remove(key);
            }
        }
        let prepared = profile::prepare(&self.current()?.content, &overlay)?;
        self.apply(&prepared).await?;
        self.commit_overlay(key, overlay, prepared).await
    }

    async fn save_dns(&mut self, settings: dns::DnsSettings) -> Result<(), String> {
        self.update_overlay(dns::OVERLAY_KEY, Some(json!(settings)))
            .await
    }

    async fn set_dns_source(&mut self, use_custom: bool) -> Result<(), String> {
        self.current()?;
        let overlay = self.state.overlay().map_err(storage_error)?;
        match dns::stored(&overlay)? {
            Some(mut settings) if settings.enabled != use_custom => {
                settings.enabled = use_custom;
                self.save_dns(settings).await
            }
            None if use_custom => Err("请先保存自定义 DNS。".into()),
            _ => Ok(()),
        }
    }

    async fn select(&mut self, name: String, node: String) -> Result<(), String> {
        let running = self.kernel.is_running();
        let current = self.current()?;
        let live_groups = if running {
            Some(self.kernel.groups().await?)
        } else {
            None
        };
        let groups = live_groups.as_ref().unwrap_or(&current.prepared.groups);
        let group = groups
            .iter()
            .find(|group| group.name == name && group.selectable)
            .ok_or("该代理组不支持手动选择出口")?;
        if !group.options.contains(&node) {
            return Err("该出口不在所选代理组中".into());
        }
        let mut overlay = self.state.overlay().map_err(storage_error)?;
        let mut selections = current.prepared.selections.clone();
        selections.insert(name.clone(), node.clone());
        overlay.insert("selected-proxies".into(), json!(selections));
        let prepared = profile::prepare(&current.content, &overlay)?;
        if running {
            if let Err(error) = self.kernel.select(&name, &node).await {
                return Err(self.rollback(error).await);
            }
        }
        self.commit_overlay("selected-proxies", overlay, prepared)
            .await
    }

    async fn commit_overlay(
        &mut self,
        key: &str,
        mut candidate: Overlay,
        prepared: Prepared,
    ) -> Result<(), String> {
        if let Err(error) = self.state.commit_overlay_field(key, candidate.remove(key)) {
            return Err(self.rollback(storage_error(error)).await);
        }
        if let Some(current) = &mut self.profile {
            current.prepared = prepared;
        }
        Ok(())
    }

    async fn apply(&mut self, prepared: &Prepared) -> Result<(), String> {
        if !self.kernel.is_running() {
            return self.kernel.validate(&prepared.yaml).await;
        }
        let current = &self.current()?.prepared;
        if (current.mixed_port, current.controller_port)
            != (prepared.mixed_port, prepared.controller_port)
        {
            return Err("新订阅使用不同监听端口，请先停止内核再导入".into());
        }
        self.kernel.validate(&prepared.yaml).await?;
        if let Err(error) = self.kernel.reload(&prepared.yaml).await {
            return Err(self.rollback(error).await);
        }
        if let Err(error) = restore_selections(&self.kernel, prepared).await {
            return Err(self.rollback(error).await);
        }
        Ok(())
    }

    async fn rollback(&mut self, original: String) -> String {
        if !self.kernel.is_running() {
            return original;
        }
        if let Some(profile) = &self.profile {
            let previous = &profile.prepared;
            if self.kernel.reload(&previous.yaml).await.is_ok()
                && restore_selections(&self.kernel, previous).await.is_ok()
            {
                return original;
            }
        }
        if self.stop().await.is_ok() {
            format!("{original}。恢复旧配置失败，内核已停止。")
        } else {
            format!("{original}。恢复配置和停止内核均失败。")
        }
    }
}

async fn restore_selections(kernel: &Kernel, prepared: &Prepared) -> Result<(), String> {
    if prepared.selections.is_empty() {
        return Ok(());
    }
    for group in kernel.groups().await? {
        if let Some(selection) = prepared.selections.get(&group.name) {
            if group.selectable
                && group.options.contains(selection)
                && group.selected.as_ref() != Some(selection)
            {
                kernel.select(&group.name, selection).await?;
            }
        }
    }
    Ok(())
}

fn validate_rule_lines(rules: &[String]) -> Result<(), String> {
    if rules
        .iter()
        .any(|rule| rule.trim().is_empty() || rule.contains(['\r', '\n']))
    {
        return Err("每条规则只能占一行，请移除空白规则".into());
    }
    Ok(())
}

fn subscription_url(input: &str) -> Result<Url, String> {
    let url = Url::parse(input.trim()).map_err(|_| "请输入有效的 HTTP 或 HTTPS 订阅链接")?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err("订阅链接须使用 HTTP 或 HTTPS".into());
    }
    Ok(url)
}

fn storage_error(_error: ControlPlaneError) -> String {
    "无法读写 Luzeflow 的本地配置".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_urls_allow_only_http_and_https() {
        assert!(subscription_url(" https://example.test/sub?token=private ").is_ok());
        assert!(subscription_url("http://127.0.0.1:8080/config.yaml").is_ok());
        assert!(subscription_url("file:///tmp/config.yaml").is_err());
        assert!(subscription_url("clash://install-config").is_err());
    }

    #[test]
    fn action_envelopes_match_desktop_bridge() {
        let action: Action = serde_json::from_value(json!({
            "action": "selectProxy",
            "group": "出口",
            "node": "DIRECT"
        }))
        .unwrap();
        assert!(
            matches!(action, Action::SelectProxy { group, node } if group == "出口" && node == "DIRECT")
        );
        assert!(
            serde_json::from_value::<Action>(json!({"action": "start", "url": "unexpected"}))
                .is_err()
        );
    }

    #[tokio::test]
    async fn committing_prepared_dns_preserves_a_concurrent_gateway_edit() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().to_path_buf();
        let state = AppState::open(directory.clone()).unwrap();
        let content = "rules: ['MATCH,DIRECT']\ndns: {enable: true, nameserver: [system], default-nameserver: [system]}\n";
        state.import_subscription(content).unwrap();
        let mut service = Workbench::new(
            directory.clone(),
            state.clone(),
            directory.join("kernel-stub"),
        )
        .unwrap();

        let view = serde_json::to_value(service.snapshot().await.dns.unwrap()).unwrap();
        let mut settings = json!({"enabled": true, "config": view["inherited"]});
        settings["config"]["nameservers"] = json!(["192.0.2.53"]);
        let mut candidate = state.overlay().unwrap();
        candidate.insert(dns::OVERLAY_KEY.into(), settings.clone());
        let prepared = profile::prepare(content, &candidate).unwrap();

        let gateway = gateway::Settings {
            dns_server: std::net::Ipv4Addr::new(192, 0, 2, 2),
            ..Default::default()
        };
        state.put_gateway(gateway.clone()).unwrap();
        service
            .commit_overlay(dns::OVERLAY_KEY, candidate, prepared)
            .await
            .unwrap();
        let persisted = AppState::open(directory).unwrap();
        assert_eq!(persisted.gateway_settings().unwrap(), gateway);
        assert_eq!(persisted.overlay().unwrap()[dns::OVERLAY_KEY], settings);
    }

    #[tokio::test]
    async fn dns_actions_preserve_subscription_and_previous_settings_on_failure() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().to_path_buf();
        let validator = directory.join("validator");
        fs::write(
            &validator,
            r#"#!/bin/sh
[ "$5" = "-t" ] || exit 2
if /usr/bin/grep -qF 'fixture://rejected' "$4"; then
    printf '%s\n' 'time=fixture level=fatal msg="Parse config error: DNS NameServer[0] unsupport scheme: fixture"' >&2
    exit 1
fi
exit 0
"#,
        )
        .unwrap();
        fs::set_permissions(&validator, fs::Permissions::from_mode(0o700)).unwrap();
        let state = AppState::open(directory.clone()).unwrap();
        let mut service = Workbench::new(directory.clone(), state, validator.clone()).unwrap();
        assert!(service.snapshot().await.dns.is_none());

        let subscription = "rules: ['MATCH,DIRECT']\ndns: {enable: true, nameserver: [system]}\n";
        service
            .execute(Action::ImportFile {
                name: "subscription.yaml".into(),
                yaml: subscription.into(),
            })
            .await
            .unwrap();
        let before = serde_json::to_value(service.snapshot().await.dns.unwrap()).unwrap();
        assert_eq!(before["source"], "subscription");
        assert_eq!(before["custom"], Value::Null);
        assert!(service.execute(Action::UseCustomDns {}).await.is_err());
        let mut config = before["inherited"].clone();
        config["nameservers"] = json!(["tls://192.0.2.53"]);
        config["bootstrapNameservers"] = json!(["system"]);

        service
            .execute(
                serde_json::from_value(json!({"action": "saveDns", "config": config})).unwrap(),
            )
            .await
            .unwrap();
        let saved = serde_json::to_value(service.snapshot().await.dns.unwrap()).unwrap();
        assert_eq!(saved["source"], "custom");
        assert_eq!(saved["custom"], config);
        let overlay_path = directory.join("overlay.yaml");
        let overlay = fs::read(&overlay_path).unwrap();

        let mut invalid = config.clone();
        invalid["nameservers"] = json!(["fixture://rejected"]);
        let error = service
            .execute(
                serde_json::from_value(json!({"action": "saveDns", "config": invalid})).unwrap(),
            )
            .await
            .unwrap_err();
        assert!(error.message.contains("DNS"));
        assert!(!error.message.contains("fixture"));
        assert_eq!(fs::read(&overlay_path).unwrap(), overlay);
        assert_eq!(
            serde_json::to_value(service.snapshot().await.dns.unwrap()).unwrap(),
            saved
        );

        service
            .execute(serde_json::from_value(json!({"action": "useProfileDns"})).unwrap())
            .await
            .unwrap();
        let state = AppState::open(directory.clone()).unwrap();
        let mut reopened = Workbench::new(directory.clone(), state, validator).unwrap();
        let restored = serde_json::to_value(reopened.snapshot().await.dns.unwrap()).unwrap();
        assert_eq!(restored["source"], "subscription");
        assert_eq!(restored["inherited"], before["inherited"]);
        assert_eq!(restored["custom"], config);
        reopened
            .execute(serde_json::from_value(json!({"action": "useCustomDns"})).unwrap())
            .await
            .unwrap();
        let resumed = serde_json::to_value(reopened.snapshot().await.dns.unwrap()).unwrap();
        assert_eq!(resumed, saved);
        assert_eq!(
            fs::read(directory.join("subscriptions/current.yaml")).unwrap(),
            subscription.as_bytes()
        );
    }
}
