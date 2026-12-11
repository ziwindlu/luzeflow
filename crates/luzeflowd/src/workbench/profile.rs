use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use luzeflow_core::{merge_overlay, strip_private_keys, DefaultPorts};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use serde_yaml_ng::Value;
use sha2::{Digest, Sha256};

use super::{dns, kernel::ProxyGroup};
use crate::state::write_private;

pub(super) const MAX_SUBSCRIPTION_BYTES: usize = 8 * 1024 * 1024;
pub(super) const USER_RULES_KEY: &str = "user-rules";
pub(super) type Overlay = Map<String, JsonValue>;

const PRIVATE_FIELDS: &[&str] = &[
    "selected-proxies",
    "external-controller-unix",
    "external-controller-pipe",
    "external-controller-tls",
    "external-controller-cors",
    "external-controller-routing-mark",
    "external-ui",
    "external-ui-name",
    "external-ui-url",
    "listeners",
    "ss-config",
    "vmess-config",
    "tuic-server",
    "tunnels",
    "authentication",
    "skip-auth-prefixes",
    "lan-allowed-ips",
    "lan-disallowed-ips",
    "tun",
    "iptables",
    "ebpf",
    "routing-mark",
];

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Source {
    File { name: String },
    Url { name: String, url: String },
}

impl Source {
    pub fn file(name: &str) -> Self {
        let name = name.rsplit(['/', '\\']).next().unwrap_or("");
        let label: String = name
            .trim()
            .chars()
            .filter(|character| !character.is_control())
            .take(160)
            .collect();
        Self::File {
            name: if label.is_empty() {
                "本地订阅".into()
            } else {
                label
            },
        }
    }

    pub fn view(&self) -> ProfileView {
        let (name, kind, can_refresh) = match self {
            Self::File { name } => (name, "file", false),
            Self::Url { name, .. } => (name, "url", true),
        };
        ProfileView {
            name: name.clone(),
            kind,
            can_refresh,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProfileView {
    name: String,
    kind: &'static str,
    can_refresh: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredSource {
    sha256: String,
    source: Source,
}

pub(super) fn read_source(directory: &Path, content: &str) -> Source {
    fs::read(directory.join("subscriptions/source.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<StoredSource>(&bytes).ok())
        .filter(|metadata| metadata.sha256 == fingerprint(content))
        .map_or_else(|| Source::file("本地订阅"), |metadata| metadata.source)
}

pub(super) fn write_source(directory: &Path, content: &str, source: &Source) -> Result<(), String> {
    let directory = directory.join("subscriptions");
    let payload = serde_json::to_vec(&StoredSource {
        sha256: fingerprint(content),
        source: source.clone(),
    })
    .map_err(|_| "无法保存订阅来源".to_string())?;
    fs::create_dir_all(&directory)
        .and_then(|()| write_private(&directory.join("source.json"), &payload))
        .map_err(|_| "无法保存订阅来源".to_string())
}

fn fingerprint(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

pub(super) struct Prepared {
    pub yaml: String,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub mode: String,
    pub proxy_count: usize,
    pub groups: Vec<ProxyGroup>,
    pub selections: BTreeMap<String, String>,
    pub rules: Vec<String>,
    pub user_rules: Vec<String>,
    pub subscription_rules: Vec<String>,
    pub rules_overridden: bool,
    pub dns: dns::DnsView,
}

pub(super) fn prepare(subscription: &str, overlay: &Overlay) -> Result<Prepared, String> {
    const PROFILE_KEYS: &[&str] = &["proxies", "proxy-groups", "proxy-providers", "rules"];
    if subscription.len() > MAX_SUBSCRIPTION_BYTES {
        return Err("订阅最大支持 8 MiB".into());
    }
    let source: Value =
        serde_yaml_ng::from_str(subscription).map_err(|_| "订阅不是有效的 Clash YAML")?;
    if !source.is_mapping() || !PROFILE_KEYS.iter().any(|key| source.get(*key).is_some()) {
        return Err("订阅须为包含节点、代理组、代理提供器或规则的 Clash YAML".into());
    }

    let overlay_yaml = serde_yaml_ng::to_string(overlay).map_err(|_| "无法读取本地覆盖配置")?;
    let merged = merge_overlay(subscription, &overlay_yaml, DefaultPorts::default())
        .map_err(|_| "无法合并订阅和本地配置，请检查 YAML 与端口")?;
    let mixed_port = match (merged.mixed_port, overlay.contains_key("mixed-port")) {
        (0, false) => luzeflow_core::overlay::DEFAULT_MIXED_PORT,
        (port, _) => port,
    };
    let controller_port = merged.kernel_api_port;
    if mixed_port == 0
        || controller_port == 0
        || mixed_port == controller_port
        || [mixed_port, controller_port].contains(&crate::DEFAULT_LISTEN_PORT)
    {
        return Err("混合端口与内核 API 端口须为不同的非零端口，且不能占用 9780".into());
    }

    let stripped = strip_private_keys(&merged.yaml).map_err(|_| "无法生成内核配置")?;
    let mut config: Value = serde_yaml_ng::from_str(&stripped).map_err(|_| "无法生成内核配置")?;
    let mapping = config.as_mapping_mut().ok_or("无法生成内核配置")?;
    for field in PRIVATE_FIELDS {
        mapping.remove(*field);
    }
    mapping.remove("secret");
    mapping.insert("allow-lan".into(), Value::Bool(false));
    mapping.insert("bind-address".into(), "127.0.0.1".into());
    mapping.insert(
        "external-controller".into(),
        format!("127.0.0.1:{controller_port}").into(),
    );
    mapping.insert("mixed-port".into(), mixed_port.into());
    mapping.insert("log-level".into(), "info".into());
    for field in ["port", "socks-port", "redir-port", "tproxy-port"] {
        mapping.insert(field.into(), 0.into());
    }
    let dns = dns::prepare(mapping, overlay)?;
    if let Some(profile) = mapping.get_mut("profile").and_then(Value::as_mapping_mut) {
        profile.insert("store-selected".into(), Value::Bool(false));
    } else if mapping.get("profile").is_none() {
        mapping.insert(
            "profile".into(),
            Value::Mapping(serde_yaml_ng::Mapping::from_iter([(
                "store-selected".into(),
                Value::Bool(false),
            )])),
        );
    }
    let mode = mapping
        .get("mode")
        .map_or(Some("rule"), Value::as_str)
        .ok_or("代理模式须为 rule、global 或 direct")?
        .to_ascii_lowercase();
    validate_mode(&mode)?;
    mapping.insert("mode".into(), Value::String(mode.clone()));

    let user_rules = match overlay.get(USER_RULES_KEY) {
        Some(value) => Vec::<String>::deserialize(value).map_err(|_| "用户规则须为字符串列表")?,
        None => Vec::new(),
    };
    let mut rules = user_rules.clone();
    if let Some(value) = mapping.get("rules") {
        rules.extend(Vec::<String>::deserialize(value).map_err(|_| "Clash 规则须为字符串列表")?);
    }
    if !user_rules.is_empty() {
        mapping.insert(
            "rules".into(),
            Value::Sequence(rules.iter().cloned().map(Value::String).collect()),
        );
    }
    let subscription_rules = source
        .get("rules")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let proxies = named_entries(mapping.get("proxies"));
    let selections = overlay
        .get("selected-proxies")
        .and_then(JsonValue::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(group, node)| Some((group.clone(), node.as_str()?.to_owned())))
        .collect();
    let groups = configured_groups(mapping.get("proxy-groups"), &proxies, &selections);
    let yaml = serde_yaml_ng::to_string(&config).map_err(|_| "无法生成内核配置")?;
    Ok(Prepared {
        yaml,
        mixed_port,
        controller_port,
        mode,
        proxy_count: proxies.len(),
        groups,
        selections,
        rules,
        user_rules,
        subscription_rules,
        rules_overridden: overlay.contains_key("rules"),
        dns,
    })
}

pub(super) fn validate_mode(mode: &str) -> Result<(), String> {
    match mode {
        "rule" | "global" | "direct" => Ok(()),
        _ => Err("代理模式须为 rule、global 或 direct".into()),
    }
}

fn named_entries(entries: Option<&Value>) -> Vec<String> {
    entries
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("name")?.as_str().map(str::to_owned))
        .collect()
}

fn configured_groups(
    definitions: Option<&Value>,
    proxies: &[String],
    selections: &BTreeMap<String, String>,
) -> Vec<ProxyGroup> {
    let mut groups = definitions
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.get("name")?.as_str()?.to_owned();
            let kind = entry.get("type")?.as_str()?.to_owned();
            let options = entry
                .get("proxies")
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            Some(group(name, kind, options, selections))
        })
        .collect::<Vec<_>>();
    if !groups.iter().any(|group| group.name == "GLOBAL") {
        let options = ["DIRECT".into(), "REJECT".into()]
            .into_iter()
            .chain(proxies.iter().cloned())
            .chain(groups.iter().map(|group| group.name.clone()))
            .collect();
        groups.push(group("GLOBAL".into(), "select".into(), options, selections));
    }
    groups
}

fn group(
    name: String,
    kind: String,
    options: Vec<String>,
    selections: &BTreeMap<String, String>,
) -> ProxyGroup {
    let selectable = kind == "select";
    let selected = selections
        .get(&name)
        .filter(|selection| options.contains(selection))
        .cloned()
        .or_else(|| options.first().filter(|_| selectable).cloned());
    ProxyGroup {
        name,
        kind,
        selected,
        options,
        selectable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compilation_limits_network_listeners_to_loopback() {
        let source = "proxies: []\nrules: ['MATCH,DIRECT']\nallow-lan: true\ntun: {enable: true}\n\
            external-controller: '0.0.0.0:9900'\nexternal-controller-unix: control.sock\n\
            mixed-port: 0\nport: 8888\ntuic-server: {enable: true}\n\
            listeners: [{name: extra, port: 8888}]\ndns: {enable: true, listen: '0.0.0.0:53'}\n";
        let compiled = prepare(source, &Overlay::new()).unwrap();
        let runtime: Value = serde_yaml_ng::from_str(&compiled.yaml).unwrap();
        assert_eq!(runtime["allow-lan"], false);
        assert_eq!(runtime["external-controller"], "127.0.0.1:9900");
        assert_eq!(runtime["mixed-port"], 7890);
        assert_eq!(runtime["port"], 0);
        assert!(runtime.get("tun").is_none());
        assert!(runtime.get("external-controller-unix").is_none());
        assert!(runtime.get("listeners").is_none());
        assert!(runtime.get("tuic-server").is_none());
        assert!(runtime["dns"].get("listen").is_none());
    }

    #[test]
    fn local_overlay_retains_rule_order_and_selected_node() {
        let source =
            "proxies: []\nproxy-groups: [{name: Exit, type: select, proxies: [DIRECT, REJECT]}]\n\
            rules: ['MATCH,DIRECT']\n";
        let overlay = json!({
            "rules": ["DOMAIN,example.test,DIRECT", "MATCH,Exit"],
            "mode": "global",
            "selected-proxies": {"Exit": "REJECT"}
        });
        let compiled = prepare(source, overlay.as_object().unwrap()).unwrap();
        assert_eq!(compiled.rules, ["DOMAIN,example.test,DIRECT", "MATCH,Exit"]);
        assert_eq!(compiled.groups[0].selected.as_deref(), Some("REJECT"));
        assert!(compiled.rules_overridden);
        assert_eq!(compiled.mode, "global");
        assert!(source.contains("'MATCH,DIRECT'"));
    }

    #[test]
    fn source_metadata_never_carries_a_url_over_to_other_content() {
        let directory = tempfile::tempdir().unwrap();
        let source = Source::Url {
            name: "example.test".into(),
            url: "https://example.test/sub?token=private".into(),
        };
        write_source(directory.path(), "proxies: []", &source).unwrap();
        let view =
            serde_json::to_value(read_source(directory.path(), "proxies: []").view()).unwrap();
        assert_eq!(
            view,
            json!({"name": "example.test", "kind": "url", "canRefresh": true})
        );
        assert!(
            !read_source(directory.path(), "rules: []")
                .view()
                .can_refresh
        );
    }
}
