use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use luzeflow_core::inspect::{validate_enable, InspectError};
use luzeflow_core::subscription::validate_subscription_yaml;
use luzeflow_core::{merge_overlay, DefaultPorts, OverlayError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::gateway::{Egress, Settings as GatewaySettings};
use crate::ControlPlaneError;

const OVERLAY_FILE: &str = "overlay.yaml";
const SUBSCRIPTION_FILE: &str = "subscriptions/current.yaml";

#[derive(Clone)]
pub struct AppState {
    data_dir: PathBuf,
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    overlay: Map<String, Value>,
    ca_trusted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    pub mixed_port: u16,
    pub kernel_api_port: u16,
    pub inspect_port: u16,
    pub overlay: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InspectSettings {
    pub enabled: bool,
    pub listen_port: u16,
    pub allowed_hosts: Vec<String>,
}

impl Default for InspectSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            listen_port: luzeflow_core::overlay::DEFAULT_INSPECT_PORT,
            allowed_hosts: Vec::new(),
        }
    }
}

impl AppState {
    pub fn open(data_dir: PathBuf) -> Result<Self, ControlPlaneError> {
        Self::open_with_ca(data_dir, false)
    }

    pub fn open_with_ca(data_dir: PathBuf, ca_trusted: bool) -> Result<Self, ControlPlaneError> {
        fs::create_dir_all(&data_dir).map_err(|err| storage_err("data directory", err))?;
        let overlay = load_overlay(&data_dir)?;
        let subscription = load_subscription(&data_dir)?;
        let yaml = overlay_to_yaml(&overlay)?;
        merge_overlay(
            subscription.as_deref().unwrap_or(""),
            &yaml,
            DefaultPorts::default(),
        )
        .map_err(overlay_err)?;
        Ok(Self {
            data_dir,
            inner: Arc::new(Mutex::new(Inner {
                overlay,
                ca_trusted,
            })),
        })
    }

    pub fn set_ca_trusted(&self, trusted: bool) -> Result<(), ControlPlaneError> {
        self.lock()?.ca_trusted = trusted;
        Ok(())
    }

    pub fn import_subscription(&self, source: &str) -> Result<(), ControlPlaneError> {
        validate_subscription_yaml(source).map_err(overlay_err)?;
        let inner = self.lock()?;
        let overlay = overlay_to_yaml(&inner.overlay)?;
        merge_overlay(source, &overlay, DefaultPorts::default()).map_err(overlay_err)?;
        let dir = self.data_dir.join("subscriptions");
        fs::create_dir_all(&dir).map_err(|err| storage_err("subscription", err))?;
        write_private(&self.data_dir.join(SUBSCRIPTION_FILE), source.as_bytes())
            .map_err(|err| storage_err("subscription", err))
    }

    pub(crate) fn subscription(&self) -> Result<Option<String>, ControlPlaneError> {
        load_subscription(&self.data_dir)
    }

    pub(crate) fn overlay(&self) -> Result<Map<String, Value>, ControlPlaneError> {
        self.lock_overlay()
    }

    pub(crate) fn sync_network_modes(
        &self,
        system_proxy: Option<bool>,
        tun: Option<bool>,
    ) -> Result<(), ControlPlaneError> {
        let mut inner = self.lock()?;
        let mut overlay = inner.overlay.clone();
        for (key, value) in [("system-proxy", system_proxy), ("tun", tun)] {
            let Some(enabled) = value else { continue };
            if !enabled && !overlay.contains_key(key) {
                continue;
            }
            let entry = overlay
                .entry(key)
                .or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            entry["enable"] = Value::Bool(enabled);
        }
        if overlay != inner.overlay {
            persist_overlay(&self.data_dir, &overlay)?;
            inner.overlay = overlay;
        }
        Ok(())
    }

    pub fn config_view(&self) -> Result<ConfigView, ControlPlaneError> {
        self.config_view_from(&self.lock()?.overlay)
    }

    pub fn replace_overlay(
        &self,
        overlay: Map<String, Value>,
    ) -> Result<ConfigView, ControlPlaneError> {
        let mut inner = self.lock()?;
        self.save_overlay(&mut inner, overlay)
    }

    pub(crate) fn commit_overlay_field(
        &self,
        key: &str,
        value: Option<Value>,
    ) -> Result<(), ControlPlaneError> {
        let mut inner = self.lock()?;
        let mut overlay = inner.overlay.clone();
        if let Some(value) = value {
            overlay.insert(key.into(), value);
        } else {
            overlay.remove(key);
        }
        self.save_overlay(&mut inner, overlay).map(|_| ())
    }

    fn save_overlay(
        &self,
        inner: &mut Inner,
        overlay: Map<String, Value>,
    ) -> Result<ConfigView, ControlPlaneError> {
        let view = self.config_view_from(&overlay)?;
        persist_overlay(&self.data_dir, &overlay)?;
        inner.overlay = overlay;
        Ok(view)
    }

    pub fn inspect_settings(&self) -> Result<InspectSettings, ControlPlaneError> {
        let overlay = self.lock_overlay()?;
        Ok(inspect_from_overlay(&overlay))
    }

    pub fn put_inspect(
        &self,
        settings: InspectSettings,
    ) -> Result<InspectSettings, ControlPlaneError> {
        validate_inspect(&settings)?;
        let mut inner = self.lock()?;
        validate_enable(settings.enabled, inner.ca_trusted, &settings.allowed_hosts).map_err(
            |err| match err {
                InspectError::CaNotTrusted => ControlPlaneError::Conflict("ca_not_trusted".into()),
                InspectError::WildcardHost => ControlPlaneError::Storage("wildcard_host".into()),
            },
        )?;
        let mut overlay = inner.overlay.clone();
        write_inspect(&mut overlay, &settings)?;
        persist_overlay(&self.data_dir, &overlay)?;
        let stored = inspect_from_overlay(&overlay);
        inner.overlay = overlay;
        Ok(stored)
    }

    pub(crate) fn gateway_settings(&self) -> Result<GatewaySettings, ControlPlaneError> {
        let overlay = self.lock_overlay()?;
        Ok(gateway_from_overlay(&overlay))
    }

    pub(crate) fn put_gateway(
        &self,
        settings: GatewaySettings,
    ) -> Result<GatewaySettings, ControlPlaneError> {
        settings
            .validate()
            .map_err(|message| ControlPlaneError::Storage(message.into()))?;
        let mut inner = self.lock()?;
        let mut overlay = inner.overlay.clone();
        write_gateway(&mut overlay, &settings);
        persist_overlay(&self.data_dir, &overlay)?;
        let stored = gateway_from_overlay(&overlay);
        inner.overlay = overlay;
        Ok(stored)
    }

    fn config_view_from(
        &self,
        overlay: &Map<String, Value>,
    ) -> Result<ConfigView, ControlPlaneError> {
        let yaml = overlay_to_yaml(overlay)?;
        let subscription = load_subscription(&self.data_dir)?;
        let runtime = merge_overlay(
            subscription.as_deref().unwrap_or(""),
            &yaml,
            DefaultPorts::default(),
        )
        .map_err(overlay_err)?;
        Ok(ConfigView {
            mixed_port: runtime.mixed_port,
            kernel_api_port: runtime.kernel_api_port,
            inspect_port: runtime.inspect_port,
            overlay: Value::Object(overlay.clone()),
        })
    }

    fn lock_overlay(&self) -> Result<Map<String, Value>, ControlPlaneError> {
        Ok(self.lock()?.overlay.clone())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>, ControlPlaneError> {
        self.inner
            .lock()
            .map_err(|_| ControlPlaneError::Storage("overlay lock was poisoned".into()))
    }
}

pub fn validate_inspect(settings: &InspectSettings) -> Result<(), ControlPlaneError> {
    if settings.listen_port == 0 {
        return Err(ControlPlaneError::Storage(
            "listenPort must be between 1 and 65535".into(),
        ));
    }
    Ok(())
}

fn inspect_from_overlay(overlay: &Map<String, Value>) -> InspectSettings {
    let mut settings = InspectSettings::default();
    if let Some(inspect) = overlay.get("inspect") {
        if let Some(enabled) =
            json_bool(inspect.get("enable")).or_else(|| json_bool(inspect.get("enabled")))
        {
            settings.enabled = enabled;
        }
        if let Some(hosts) = json_string_list(inspect.get("allowed-hosts"))
            .or_else(|| json_string_list(inspect.get("allowedHosts")))
        {
            settings.allowed_hosts = hosts;
        }
        if let Some(port) = inspect
            .get("listen-port")
            .and_then(json_u16)
            .or_else(|| inspect.get("listenPort").and_then(json_u16))
        {
            settings.listen_port = port;
        }
    }
    if let Some(port) = overlay.get("inspect-port").and_then(json_u16) {
        settings.listen_port = port;
    }
    settings
}

fn gateway_from_overlay(overlay: &Map<String, Value>) -> GatewaySettings {
    let mut settings = GatewaySettings::default();
    let Some(gateway) = overlay.get("gateway") else {
        return settings;
    };
    if let Some(name) = json_string(gateway.get("interface-name"))
        .or_else(|| json_string(gateway.get("interfaceName")))
    {
        settings.interface_name = name;
    }
    if let Some(subnet) = json_string(gateway.get("subnet")) {
        settings.subnet = subnet;
    }
    settings.lan = gateway
        .get("lan")
        .and_then(|value| serde_json::from_value(value.clone()).ok());
    settings.vlan_id = gateway.get("vlan-id").and_then(json_u16);
    if gateway.get("egress").and_then(Value::as_str) == Some("tailscale") {
        settings.egress = Egress::Tailscale;
    }
    if let Some(dns) = gateway
        .get("dns-server")
        .and_then(Value::as_str)
        .and_then(|dns| dns.parse().ok())
    {
        settings.dns_server = dns;
    }
    settings
}

fn write_inspect(
    overlay: &mut Map<String, Value>,
    settings: &InspectSettings,
) -> Result<(), ControlPlaneError> {
    let mut inspect = match overlay.get("inspect") {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    inspect.insert("enable".to_string(), Value::Bool(settings.enabled));
    inspect.insert(
        "allowed-hosts".to_string(),
        serde_json::to_value(&settings.allowed_hosts).map_err(storage_msg)?,
    );
    inspect.remove("enabled");
    inspect.remove("allowedHosts");
    inspect.remove("listenPort");
    inspect.remove("listen-port");
    overlay.insert("inspect".to_string(), Value::Object(inspect));
    overlay.insert(
        "inspect-port".to_string(),
        Value::from(settings.listen_port),
    );
    Ok(())
}

fn write_gateway(overlay: &mut Map<String, Value>, settings: &GatewaySettings) {
    overlay.insert(
        "gateway".to_string(),
        Value::Object(Map::from_iter([
            ("enable".to_string(), Value::Bool(false)),
            (
                "interface-name".to_string(),
                Value::String(settings.interface_name.clone()),
            ),
            ("subnet".to_string(), Value::String(settings.subnet.clone())),
            ("lan".to_string(), serde_json::json!(settings.lan)),
            ("vlan-id".to_string(), serde_json::json!(settings.vlan_id)),
            ("egress".to_string(), serde_json::json!(settings.egress)),
            (
                "dns-server".to_string(),
                Value::String(settings.dns_server.to_string()),
            ),
        ])),
    );
}

fn json_bool(value: Option<&Value>) -> Option<bool> {
    value.and_then(Value::as_bool)
}

fn json_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn json_string_list(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

fn load_overlay(data_dir: &Path) -> Result<Map<String, Value>, ControlPlaneError> {
    let path = data_dir.join(OVERLAY_FILE);
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(&path).map_err(|err| storage_err("overlay", err))?;
    parse_overlay_yaml(&text)
}

fn load_subscription(data_dir: &Path) -> Result<Option<String>, ControlPlaneError> {
    match fs::read_to_string(data_dir.join(SUBSCRIPTION_FILE)) {
        Ok(source) => Ok(Some(source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(storage_err("subscription", error)),
    }
}

fn persist_overlay(data_dir: &Path, overlay: &Map<String, Value>) -> Result<(), ControlPlaneError> {
    let path = data_dir.join(OVERLAY_FILE);
    let yaml = overlay_to_yaml(overlay)?;
    write_private(&path, yaml.as_bytes()).map_err(|err| storage_err("overlay", err))
}

pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent directory"))?;
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    Ok(())
}

fn parse_overlay_yaml(text: &str) -> Result<Map<String, Value>, ControlPlaneError> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let value: Value =
        serde_yaml_ng::from_str(text).map_err(|err| ControlPlaneError::Storage(err.to_string()))?;
    match value {
        Value::Object(map) => Ok(map),
        Value::Null => Ok(Map::new()),
        _ => Err(ControlPlaneError::Storage("invalid_overlay".into())),
    }
}

fn overlay_to_yaml(overlay: &Map<String, Value>) -> Result<String, ControlPlaneError> {
    serde_yaml_ng::to_string(&Value::Object(overlay.clone()))
        .map_err(|err| ControlPlaneError::Storage(err.to_string()))
}

fn json_u16(value: &Value) -> Option<u16> {
    match value {
        Value::Number(num) => num.as_u64().and_then(|n| u16::try_from(n).ok()),
        Value::String(raw) => raw.parse().ok(),
        _ => None,
    }
}

fn overlay_err(err: OverlayError) -> ControlPlaneError {
    ControlPlaneError::Storage(match err {
        OverlayError::SubscriptionNotMapping => "subscription_not_mapping".into(),
        OverlayError::OverlayNotMapping
        | OverlayError::InvalidPort { .. }
        | OverlayError::Parse(_) => "invalid_overlay".into(),
        other => other.to_string(),
    })
}

fn storage_err(what: &str, err: std::io::Error) -> ControlPlaneError {
    ControlPlaneError::Storage(format!("failed to write {what}: {err}"))
}

fn storage_msg(err: impl ToString) -> ControlPlaneError {
    ControlPlaneError::Storage(err.to_string())
}
