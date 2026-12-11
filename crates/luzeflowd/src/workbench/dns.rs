use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping, Value};

use super::profile::Overlay;

pub(super) const OVERLAY_KEY: &str = "dns-override";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DnsSettings {
    pub enabled: bool,
    pub config: DnsConfig,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DnsConfig {
    enabled: bool,
    mode: DnsMode,
    ipv6: bool,
    nameservers: Vec<String>,
    bootstrap_nameservers: Vec<String>,
    proxy_nameservers: Vec<String>,
    direct_nameservers: Vec<String>,
    fallback_nameservers: Vec<String>,
    respect_rules: bool,
    direct_follow_policy: bool,
    use_hosts: bool,
    use_system_hosts: bool,
    fake_ip_range: String,
    fake_ip_range6: String,
    fake_ip_filter_mode: FilterMode,
    fake_ip_filter: Vec<String>,
    policies: Vec<DnsRow>,
    hosts: Vec<DnsRow>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum DnsMode {
    RedirHost,
    FakeIp,
    Normal,
}

impl DnsMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::RedirHost => "redir-host",
            Self::FakeIp => "fake-ip",
            Self::Normal => "normal",
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum FilterMode {
    Blacklist,
    Whitelist,
    Rule,
}

impl FilterMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Blacklist => "blacklist",
            Self::Whitelist => "whitelist",
            Self::Rule => "rule",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DnsRow {
    domain: String,
    values: Vec<String>,
}

#[derive(Clone, Serialize)]
pub(super) struct DnsView {
    source: &'static str,
    inherited: DnsConfig,
    custom: Option<DnsConfig>,
}

pub(super) fn stored(overlay: &Overlay) -> Result<Option<DnsSettings>, String> {
    overlay
        .get(OVERLAY_KEY)
        .map(|value| DnsSettings::deserialize(value).map_err(|_| "自定义 DNS 配置格式无效".into()))
        .transpose()
}

pub(super) fn prepare(mapping: &mut Mapping, overlay: &Overlay) -> Result<DnsView, String> {
    let settings = stored(overlay)?;
    let inherited = DnsConfig::inherited(mapping);
    let source = match &settings {
        Some(settings) if settings.enabled => {
            settings.config.validate()?;
            settings.config.apply(mapping);
            "custom"
        }
        _ if overlay.contains_key("dns") || overlay.contains_key("hosts") => "overlay",
        _ => "subscription",
    };
    strip_listeners(mapping);

    Ok(DnsView {
        source,
        inherited,
        custom: settings.map(|settings| settings.config),
    })
}

impl DnsConfig {
    fn inherited(mapping: &Mapping) -> Self {
        let dns = merged_field(mapping, "dns").and_then(Value::as_mapping);
        let field = |key: &str| dns.and_then(|dns| merged_field(dns, key));
        let flag = |key, default| read_flag(field(key), default);
        let list = |key| read_list(field(key));
        let text = |key| field(key).and_then(Value::as_str).unwrap_or("").to_owned();

        Self {
            enabled: flag("enable", false),
            mode: match text("enhanced-mode").to_ascii_lowercase().as_str() {
                "fake-ip" => DnsMode::FakeIp,
                "normal" => DnsMode::Normal,
                _ => DnsMode::RedirHost,
            },
            ipv6: flag("ipv6", false),
            nameservers: list("nameserver"),
            bootstrap_nameservers: list("default-nameserver"),
            proxy_nameservers: list("proxy-server-nameserver"),
            direct_nameservers: list("direct-nameserver"),
            fallback_nameservers: list("fallback"),
            respect_rules: flag("respect-rules", false),
            direct_follow_policy: flag("direct-nameserver-follow-policy", false),
            use_hosts: flag("use-hosts", true),
            use_system_hosts: flag("use-system-hosts", true),
            fake_ip_range: text("fake-ip-range"),
            fake_ip_range6: text("fake-ip-range6"),
            fake_ip_filter_mode: match text("fake-ip-filter-mode").to_ascii_lowercase().as_str() {
                "whitelist" => FilterMode::Whitelist,
                "rule" => FilterMode::Rule,
                _ => FilterMode::Blacklist,
            },
            fake_ip_filter: list("fake-ip-filter"),
            policies: read_rows(field("nameserver-policy")),
            hosts: read_rows(merged_field(mapping, "hosts")),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if self.bootstrap_nameservers.is_empty() {
            return Err("DNS default-nameserver 至少需要一项".into());
        }
        if self.enabled && self.nameservers.is_empty() {
            return Err("启用 DNS 时，nameserver 至少需要一项".into());
        }
        if self.respect_rules && self.proxy_nameservers.is_empty() {
            return Err("启用 DNS respect-rules 时，proxy-server-nameserver 至少需要一项".into());
        }
        for (field, values) in [
            ("nameserver", &self.nameservers),
            ("default-nameserver", &self.bootstrap_nameservers),
            ("proxy-server-nameserver", &self.proxy_nameservers),
            ("direct-nameserver", &self.direct_nameservers),
            ("fallback", &self.fallback_nameservers),
            ("fake-ip-filter", &self.fake_ip_filter),
        ] {
            validate_values(field, values)?;
        }
        validate_rows("nameserver-policy", &self.policies)?;
        validate_rows("hosts", &self.hosts)?;
        validate_cidr::<Ipv4Addr>("fake-ip-range", &self.fake_ip_range, 32)?;
        validate_cidr::<Ipv6Addr>("fake-ip-range6", &self.fake_ip_range6, 128)
    }

    fn apply(&self, mapping: &mut Mapping) {
        let mut dns = mapping
            .get_mut("dns")
            .and_then(Value::as_mapping_mut)
            .map(std::mem::take)
            .or_else(|| {
                merged_field(mapping, "dns")
                    .and_then(Value::as_mapping)
                    .cloned()
            })
            .unwrap_or_default();
        dns.extend(
            [
                ("enable", self.enabled.into()),
                ("enhanced-mode", self.mode.as_str().into()),
                ("ipv6", self.ipv6.into()),
                ("nameserver", self.nameservers.as_slice().into()),
                (
                    "default-nameserver",
                    self.bootstrap_nameservers.as_slice().into(),
                ),
                (
                    "proxy-server-nameserver",
                    self.proxy_nameservers.as_slice().into(),
                ),
                (
                    "direct-nameserver",
                    self.direct_nameservers.as_slice().into(),
                ),
                ("fallback", self.fallback_nameservers.as_slice().into()),
                ("respect-rules", self.respect_rules.into()),
                (
                    "direct-nameserver-follow-policy",
                    self.direct_follow_policy.into(),
                ),
                ("use-hosts", self.use_hosts.into()),
                ("use-system-hosts", self.use_system_hosts.into()),
                ("fake-ip-range", self.fake_ip_range.as_str().into()),
                ("fake-ip-range6", self.fake_ip_range6.as_str().into()),
                (
                    "fake-ip-filter-mode",
                    self.fake_ip_filter_mode.as_str().into(),
                ),
                ("fake-ip-filter", self.fake_ip_filter.as_slice().into()),
                ("nameserver-policy", write_rows(&self.policies)),
            ]
            .into_iter()
            .map(|(key, value)| (key.into(), value)),
        );
        mapping.insert("dns".into(), dns.into());
        mapping.insert("hosts".into(), write_rows(&self.hosts));
    }
}

fn merged_field<'mapping>(mapping: &'mapping Mapping, key: &str) -> Option<&'mapping Value> {
    mapping
        .get(key)
        .or_else(|| merge_sources(mapping).find_map(|source| merged_field(source, key)))
}

fn merge_sources(mapping: &Mapping) -> impl DoubleEndedIterator<Item = &Mapping> {
    let sources = match mapping.get("<<") {
        Some(Value::Sequence(sources)) => sources.as_slice(),
        Some(source @ Value::Mapping(_)) => std::slice::from_ref(source),
        _ => &[],
    };
    sources.iter().filter_map(Value::as_mapping)
}

fn strip_listeners(mapping: &mut Mapping) {
    visit_merged_mappings(mapping, |profile| {
        if let Some(dns) = profile.get_mut("dns").and_then(Value::as_mapping_mut) {
            visit_merged_mappings(dns, |dns| {
                dns.shift_remove("listen");
            });
        }
    });
}

fn visit_merged_mappings(mapping: &mut Mapping, mut visit: impl FnMut(&mut Mapping)) {
    let mut pending = vec![mapping];
    while let Some(mapping) = pending.pop() {
        visit(mapping);
        match mapping.get_mut("<<") {
            Some(Value::Mapping(merged)) => pending.push(merged),
            Some(Value::Sequence(merged)) => {
                pending.extend(merged.iter_mut().filter_map(Value::as_mapping_mut));
            }
            _ => {}
        }
    }
}

fn read_flag(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => match value.as_str() {
            "y" | "Y" | "yes" | "Yes" | "YES" | "on" | "On" | "ON" => true,
            "n" | "N" | "no" | "No" | "NO" | "off" | "Off" | "OFF" => false,
            _ => default,
        },
        _ => default,
    }
}

fn read_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn read_rows(value: Option<&Value>) -> Vec<DnsRow> {
    let Some(mapping) = value.and_then(Value::as_mapping) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![mapping];
    while let Some(mapping) = pending.pop() {
        for (key, values) in mapping {
            let Some(domain) = key.as_str() else {
                continue;
            };
            if domain == "<<" || !seen.insert(domain) {
                continue;
            }
            let values = match values {
                Value::String(value) => vec![value.clone()],
                Value::Sequence(_) => read_list(Some(values)),
                _ => continue,
            };
            rows.push(DnsRow {
                domain: domain.to_owned(),
                values,
            });
        }
        pending.extend(merge_sources(mapping).rev());
    }
    rows
}

fn write_rows(rows: &[DnsRow]) -> Value {
    Value::Mapping(
        rows.iter()
            .map(|row| (row.domain.as_str().into(), row.values.as_slice().into()))
            .collect(),
    )
}

fn validate_values(field: &str, values: &[String]) -> Result<(), String> {
    if values.iter().any(|value| value.trim().is_empty()) {
        return Err(format!("DNS {field} 不能包含空白条目"));
    }
    if values.iter().any(|value| has_line_break_or_control(value)) {
        return Err(format!("DNS {field} 的每项须为单行且不能包含控制字符"));
    }
    Ok(())
}

fn validate_rows(field: &str, rows: &[DnsRow]) -> Result<(), String> {
    let mut domains = HashSet::new();
    for row in rows {
        if row.domain.trim().is_empty() || row.values.is_empty() {
            return Err(format!("DNS {field} 每行须填写域名和至少一个值"));
        }
        if has_line_break_or_control(&row.domain) {
            return Err(format!("DNS {field} 的域名须为单行且不能包含控制字符"));
        }
        validate_values(field, &row.values)?;
        if !domains.insert(row.domain.as_str()) {
            return Err(format!("DNS {field} 不能有重复的域名键"));
        }
    }
    Ok(())
}

fn has_line_break_or_control(value: &str) -> bool {
    value
        .chars()
        .any(|character| character.is_control() || matches!(character, '\u{2028}' | '\u{2029}'))
}

fn validate_cidr<Address: FromStr>(field: &str, value: &str, max_bits: u8) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let valid = value.rsplit_once('/').is_some_and(|(address, bits)| {
        address.parse::<Address>().is_ok()
            && bits.bytes().all(|byte| byte.is_ascii_digit())
            && (bits.len() == 1 || !bits.starts_with('0'))
            && bits.parse::<u8>().is_ok_and(|bits| bits <= max_bits)
    });
    if !valid {
        return Err(format!("DNS {field} 须为对应地址族的 CIDR 前缀"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value as JsonValue};

    use super::*;

    fn custom_config() -> JsonValue {
        json!({
            "enabled": true,
            "mode": "fake-ip",
            "ipv6": true,
            "nameservers": ["https://resolver.example/dns-query", "system"],
            "bootstrapNameservers": ["192.0.2.53"],
            "proxyNameservers": ["192.0.2.54"],
            "directNameservers": ["192.0.2.55"],
            "fallbackNameservers": ["192.0.2.56"],
            "respectRules": true,
            "directFollowPolicy": true,
            "useHosts": false,
            "useSystemHosts": false,
            "fakeIpRange": "",
            "fakeIpRange6": "fd00::/64",
            "fakeIpFilterMode": "rule",
            "fakeIpFilter": ["DOMAIN,local.example,real-ip"],
            "policies": [
                {"domain": "z.example", "values": ["192.0.2.57", "192.0.2.58"]},
                {"domain": "a.example", "values": ["192.0.2.59"]}
            ],
            "hosts": [
                {"domain": "z.example", "values": ["target.example"]},
                {"domain": "a.example", "values": ["192.0.2.60", "2001:db8::1"]}
            ]
        })
    }

    fn overlay_with(enabled: bool, config: JsonValue) -> Overlay {
        Overlay::from_iter([(
            OVERLAY_KEY.into(),
            json!({ "enabled": enabled, "config": config }),
        )])
    }

    #[test]
    fn defaults_have_the_exact_view_shape_and_ignore_subscription_override() {
        let mut mapping = Mapping::new();
        mapping.insert(OVERLAY_KEY.into(), "not local settings".into());
        let original = mapping.clone();
        let view = prepare(&mut mapping, &Overlay::new()).unwrap();

        assert_eq!(mapping, original);
        assert_eq!(
            json!(view.clone()),
            json!({
                "source": "subscription",
                "custom": null,
                "inherited": {
                    "enabled": false,
                    "mode": "redir-host",
                    "ipv6": false,
                    "nameservers": [],
                    "bootstrapNameservers": [],
                    "proxyNameservers": [],
                    "directNameservers": [],
                    "fallbackNameservers": [],
                    "respectRules": false,
                    "directFollowPolicy": false,
                    "useHosts": true,
                    "useSystemHosts": true,
                    "fakeIpRange": "",
                    "fakeIpRange6": "",
                    "fakeIpFilterMode": "blacklist",
                    "fakeIpFilter": [],
                    "policies": [],
                    "hosts": []
                }
            })
        );
    }

    #[test]
    fn inherits_legacy_overlay_scalars_and_lists_in_order() {
        let mut overlay = Overlay::new();
        overlay.insert("hosts".into(), json!({ "z.example": "target.example" }));
        let mut mapping: Mapping = serde_yaml_ng::from_str(
            r#"
            dns:
              enable: true
              listen: 0.0.0.0:53
              enhanced-mode: FAKE-IP
              use-hosts: off
              nameserver: [system]
              default-nameserver: []
              nameserver-policy:
                z.example: 192.0.2.53
                a.example: [192.0.2.54, 192.0.2.55]
            hosts:
              z.example: target.example
            "#,
        )
        .unwrap();
        let mut expected = mapping.clone();
        expected
            .get_mut("dns")
            .unwrap()
            .as_mapping_mut()
            .unwrap()
            .shift_remove("listen");

        let view = json!(prepare(&mut mapping, &overlay).unwrap());

        assert_eq!(view["source"], "overlay");
        assert_eq!(view["inherited"]["enabled"], true);
        assert_eq!(view["inherited"]["mode"], "fake-ip");
        assert_eq!(view["inherited"]["useHosts"], false);
        assert_eq!(view["inherited"]["nameservers"], json!(["system"]));
        assert_eq!(
            view["inherited"]["policies"],
            json!([
                {"domain": "z.example", "values": ["192.0.2.53"]},
                {"domain": "a.example", "values": ["192.0.2.54", "192.0.2.55"]}
            ])
        );
        assert_eq!(
            view["inherited"]["hosts"],
            json!([{"domain": "z.example", "values": ["target.example"]}])
        );
        assert_eq!(mapping, expected);
    }

    #[test]
    fn strips_listeners_from_yaml_merge_sources() {
        let mut mapping: Mapping = serde_yaml_ng::from_str(
            r#"
            <<:
              dns:
                <<:
                  - {listen: '127.0.0.1:53', cache-algorithm: arc}
                  - listen: '127.0.0.1:54'
                    <<: {listen: '127.0.0.1:55', nameserver: [system]}
                enable: true
            "#,
        )
        .unwrap();

        let view = json!(prepare(&mut mapping, &Overlay::new()).unwrap());
        let dns = &mapping["<<"]["dns"]["<<"];

        assert_eq!(view["inherited"]["nameservers"], json!(["system"]));
        assert!(dns[0].get("listen").is_none());
        assert!(dns[1].get("listen").is_none());
        assert!(dns[1]["<<"].get("listen").is_none());
        assert_eq!(dns[0]["cache-algorithm"].as_str(), Some("arc"));

        let overlay = overlay_with(true, custom_config());
        prepare(&mut mapping, &overlay).unwrap();
        let dns = mapping["dns"].as_mapping().unwrap();
        assert_eq!(merged_field(dns, "cache-algorithm"), Some(&"arc".into()));
        assert!(merged_field(dns, "listen").is_none());
    }

    #[test]
    fn editing_inherited_dns_preserves_normal_mode_and_merged_rows() {
        let mut mapping: Mapping = serde_yaml_ng::from_str(
            r#"
            hosts:
              z.example: local.example
              <<:
                - <<: &defaults
                    shared.example: [192.0.2.1, 192.0.2.2]
                    a.example: 192.0.2.3
                - shared.example: 192.0.2.4
                  b.example: 192.0.2.5
              a.example: explicit.example
            dns:
              enable: true
              enhanced-mode: normal
              nameserver: [system]
              default-nameserver: [192.0.2.53]
              nameserver-policy:
                <<: *defaults
                a.example: system
            "#,
        )
        .unwrap();
        let original = mapping.clone();
        let mut config = json!(prepare(&mut mapping, &Overlay::new()).unwrap().inherited);
        assert_eq!(mapping, original);
        assert_eq!(
            config["hosts"],
            json!([
                {"domain": "z.example", "values": ["local.example"]},
                {"domain": "a.example", "values": ["explicit.example"]},
                {"domain": "shared.example", "values": ["192.0.2.1", "192.0.2.2"]},
                {"domain": "b.example", "values": ["192.0.2.5"]}
            ])
        );
        assert_eq!(
            config["policies"],
            json!([
                {"domain": "a.example", "values": ["system"]},
                {"domain": "shared.example", "values": ["192.0.2.1", "192.0.2.2"]}
            ])
        );
        assert_eq!(config["mode"], "normal");

        config["nameservers"] = json!(["192.0.2.54"]);
        prepare(&mut mapping, &overlay_with(true, config.clone())).unwrap();
        assert_eq!(mapping["dns"]["enhanced-mode"].as_str(), Some("normal"));
        assert!(mapping["hosts"].get("<<").is_none());
        assert!(mapping["dns"]["nameserver-policy"].get("<<").is_none());
        let applied = prepare(&mut mapping, &Overlay::new()).unwrap();
        assert_eq!(json!(applied.inherited), config);
    }

    #[test]
    fn applies_custom_fields_and_keeps_other_dns_keys_and_row_order() {
        let config = custom_config();
        let overlay = overlay_with(true, config.clone());
        let mut mapping: Mapping = serde_yaml_ng::from_str(
            r#"
            dns:
              enable: false
              listen: 0.0.0.0:53
              listen-routing-mark: 12
              prefer-h3: true
              cache-algorithm: arc
              fallback-filter: {geoip: false}
              proxy-server-nameserver-policy: {proxy.example: system}
              nameserver: [inherited.example]
            hosts: {inherited.example: 192.0.2.1}
            mode: direct
            "#,
        )
        .unwrap();

        let view = json!(prepare(&mut mapping, &overlay).unwrap());
        assert_eq!(view["source"], "custom");
        assert_eq!(view["custom"], config);
        assert_eq!(
            view["inherited"]["nameservers"],
            json!(["inherited.example"])
        );

        let expected: Mapping = serde_yaml_ng::from_str(
            r#"
            dns:
              enable: true
              listen-routing-mark: 12
              prefer-h3: true
              cache-algorithm: arc
              fallback-filter: {geoip: false}
              proxy-server-nameserver-policy: {proxy.example: system}
              nameserver: [https://resolver.example/dns-query, system]
              enhanced-mode: fake-ip
              ipv6: true
              default-nameserver: [192.0.2.53]
              proxy-server-nameserver: [192.0.2.54]
              direct-nameserver: [192.0.2.55]
              fallback: [192.0.2.56]
              respect-rules: true
              direct-nameserver-follow-policy: true
              use-hosts: false
              use-system-hosts: false
              fake-ip-range: ""
              fake-ip-range6: fd00::/64
              fake-ip-filter-mode: rule
              fake-ip-filter: ["DOMAIN,local.example,real-ip"]
              nameserver-policy:
                z.example: [192.0.2.57, 192.0.2.58]
                a.example: [192.0.2.59]
            hosts:
              z.example: [target.example]
              a.example: [192.0.2.60, '2001:db8::1']
            mode: direct
            "#,
        )
        .unwrap();
        assert_eq!(mapping, expected);

        let runtime: Value =
            serde_yaml_ng::from_str(&serde_yaml_ng::to_string(&mapping).unwrap()).unwrap();
        for rows in [&runtime["dns"]["nameserver-policy"], &runtime["hosts"]] {
            let domains: Vec<_> = rows
                .as_mapping()
                .unwrap()
                .keys()
                .map(Value::as_str)
                .collect();
            assert_eq!(domains, [Some("z.example"), Some("a.example")]);
        }
    }

    #[test]
    fn suspended_override_keeps_the_saved_values_without_validating_them() {
        let mut config = custom_config();
        config["bootstrapNameservers"] = json!([]);
        let overlay = overlay_with(false, config.clone());
        let mut mapping: Mapping =
            serde_yaml_ng::from_str("dns: {enable: true, nameserver: [system]}\nhosts: null")
                .unwrap();
        let original = mapping.clone();

        let view = json!(prepare(&mut mapping, &overlay).unwrap());

        assert_eq!(view["source"], "subscription");
        assert_eq!(view["custom"], config);
        assert_eq!(view["inherited"]["nameservers"], json!(["system"]));
        assert_eq!(mapping, original);
        assert!(!stored(&overlay).unwrap().unwrap().enabled);
    }

    #[test]
    fn validates_active_override_structure_without_exposing_values() {
        let cases = [
            ("bootstrapNameservers", json!([]), "default-nameserver"),
            ("nameservers", json!([]), "nameserver"),
            ("proxyNameservers", json!([]), "proxy-server-nameserver"),
            ("directNameservers", json!([" \t"]), "direct-nameserver"),
            ("fakeIpFilter", json!(["\n"]), "fake-ip-filter"),
            (
                "policies",
                json!([{"domain": " ", "values": ["192.0.2.53"]}]),
                "nameserver-policy",
            ),
            (
                "policies",
                json!([{"domain": "private.example", "values": []}]),
                "nameserver-policy",
            ),
            (
                "hosts",
                json!([{"domain": "private.example", "values": [" "]}]),
                "hosts",
            ),
        ];
        for (field, value, expected_field) in cases {
            let mut config = custom_config();
            config[field] = value;
            let mut mapping: Mapping = serde_yaml_ng::from_str("dns: {enable: false}").unwrap();
            let original = mapping.clone();
            let error = prepare(&mut mapping, &overlay_with(true, config))
                .err()
                .unwrap();
            assert!(error.contains(expected_field));
            assert!(!error.contains("private.example"));
            assert_eq!(mapping, original);
        }
        for table in ["policies", "hosts"] {
            let mut config = custom_config();
            config[table][1]["domain"] = config[table][0]["domain"].clone();
            let error = prepare(&mut Mapping::new(), &overlay_with(true, config))
                .err()
                .unwrap();
            assert!(error.contains("重复"));
            assert!(!error.contains("z.example"));
        }
    }

    #[test]
    fn rejects_line_breaks_and_control_characters_in_custom_entries() {
        for (field, value) in [
            ("nameservers", json!(["one.example\ntwo.example"])),
            ("fakeIpFilter", json!(["one.example\u{2028}two.example"])),
            (
                "policies",
                json!([{"domain": "one.example\r", "values": ["192.0.2.53"]}]),
            ),
            (
                "hosts",
                json!([{"domain": "one.example", "values": ["alias\0.example"]}]),
            ),
        ] {
            let mut config = custom_config();
            config[field] = value;
            let error = prepare(&mut Mapping::new(), &overlay_with(true, config))
                .err()
                .unwrap();
            assert!(error.contains("单行"));
            assert!(!error.contains("one.example"));
        }
    }

    #[test]
    fn validates_nonempty_cidr_pools_for_their_address_families() {
        for (field, value) in [
            ("fakeIpRange", "::1/128"),
            ("fakeIpRange", "198.18.0.1"),
            ("fakeIpRange", "198.18.0.1/33"),
            ("fakeIpRange", "198.18.0.1/016"),
            ("fakeIpRange", "198.18.0.1/+16"),
            ("fakeIpRange6", "198.18.0.0/16"),
            ("fakeIpRange6", "fd00::/129"),
            ("fakeIpRange6", "fe80::1%en0/64"),
        ] {
            let mut config = custom_config();
            config[field] = json!(value);
            let error = prepare(&mut Mapping::new(), &overlay_with(true, config))
                .err()
                .unwrap();
            assert!(error.contains("CIDR"));
            assert!(!error.contains(value));
        }

        let mut config = custom_config();
        config["fakeIpRange"] = json!("198.18.0.1/16");
        config["fakeIpRange6"] = json!("::ffff:192.0.2.1/128");
        assert!(prepare(&mut Mapping::new(), &overlay_with(true, config)).is_ok());
    }

    #[test]
    fn dns_can_be_disabled_inside_an_active_override() {
        let mut config = custom_config();
        config["enabled"] = json!(false);
        config["nameservers"] = json!([]);
        let mut mapping: Mapping =
            serde_yaml_ng::from_str("dns: {enable: true, nameserver: [system]}").unwrap();

        let view = json!(prepare(&mut mapping, &overlay_with(true, config)).unwrap());

        assert_eq!(view["source"], "custom");
        assert_eq!(view["inherited"]["enabled"], true);
        assert_eq!(mapping["dns"]["enable"], Value::Bool(false));
        assert_eq!(mapping["dns"]["nameserver"], Value::Sequence(Vec::new()));
    }

    #[test]
    fn stored_requires_the_exact_shape_and_redacts_deserialization_errors() {
        let mut unknown_setting = overlay_with(true, custom_config());
        unknown_setting.get_mut(OVERLAY_KEY).unwrap()["private.example"] = json!(true);
        assert_eq!(
            stored(&unknown_setting).err().unwrap(),
            "自定义 DNS 配置格式无效"
        );

        for (field, value) in [
            ("mode", json!("private.example")),
            ("nameservers", json!([false])),
            (
                "hosts",
                json!([{"domain": "example", "values": ["x"], "private.example": true}]),
            ),
            ("private.example", json!(true)),
        ] {
            let mut config = custom_config();
            config[field] = value;
            assert_eq!(
                stored(&overlay_with(true, config)).err().unwrap(),
                "自定义 DNS 配置格式无效"
            );
        }
    }

    #[test]
    fn applies_large_fake_ip_filter() {
        let filters: Vec<_> = (0..5000)
            .map(|index| format!("DOMAIN,host-{index}.example,real-ip"))
            .collect();
        let mut config = custom_config();
        config["fakeIpFilter"] = json!(filters);
        let mut mapping = Mapping::new();
        prepare(&mut mapping, &overlay_with(true, config)).unwrap();
        assert_eq!(
            mapping["dns"]["fake-ip-filter"],
            Value::from(filters.as_slice())
        );
    }
}
