use indexmap::IndexMap;
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};

pub const DEFAULT_MIXED_PORT: u16 = 7890;
pub const DEFAULT_KERNEL_API_PORT: u16 = 9090;
pub const DEFAULT_INSPECT_PORT: u16 = 9782;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultPorts {
    pub mixed: u16,
    pub kernel_api: u16,
    pub inspect: u16,
}

impl Default for DefaultPorts {
    fn default() -> Self {
        Self {
            mixed: DEFAULT_MIXED_PORT,
            kernel_api: DEFAULT_KERNEL_API_PORT,
            inspect: DEFAULT_INSPECT_PORT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuntimeConfig {
    pub yaml: String,
    pub mixed_port: u16,
    pub kernel_api_port: u16,
    pub inspect_port: u16,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OverlayError {
    #[error("subscription YAML is not a mapping")]
    SubscriptionNotMapping,
    #[error("overlay YAML is not a mapping")]
    OverlayNotMapping,
    #[error("failed to parse YAML: {0}")]
    Parse(String),
    #[error("failed to serialize YAML: {0}")]
    Serialize(String),
    #[error("port `{key}` is not a valid u16")]
    InvalidPort { key: &'static str },
}

/// Merge overlay onto a subscription mapping.
///
/// The subscription string is never rewritten: this function only reads it.
/// Overlay keys replace subscription keys at the top level (sequences included).
/// Missing mixed / kernel API / inspect ports are filled in the runtime YAML only.
pub fn merge_overlay(
    subscription_yaml: &str,
    overlay_yaml: &str,
    defaults: DefaultPorts,
) -> Result<RuntimeConfig, OverlayError> {
    let subscription = parse_mapping(subscription_yaml, OverlayError::SubscriptionNotMapping)?;
    let overlay = parse_mapping(overlay_yaml, OverlayError::OverlayNotMapping)?;

    let mut merged = subscription;
    for (key, value) in overlay {
        merged.insert(key, value);
    }

    if !merged.contains_key("mixed-port") {
        merged.insert(
            "mixed-port".to_string(),
            Value::Number(defaults.mixed.into()),
        );
    }
    if !merged.contains_key("external-controller") {
        merged.insert(
            "external-controller".to_string(),
            Value::String(format!("127.0.0.1:{}", defaults.kernel_api)),
        );
    }
    if !merged.contains_key("inspect-port") {
        merged.insert(
            "inspect-port".to_string(),
            Value::Number(defaults.inspect.into()),
        );
    }

    let mixed_port = required_port(&merged, "mixed-port")?;
    let kernel_api_port = controller_port(&merged, defaults.kernel_api)?;
    let inspect_port = required_port(&merged, "inspect-port")?;

    let yaml = serde_yaml_ng::to_string(&Value::Mapping(mapping_from(merged)))
        .map_err(|err| OverlayError::Serialize(err.to_string()))?;

    Ok(RuntimeConfig {
        yaml,
        mixed_port,
        kernel_api_port,
        inspect_port,
    })
}

const PRIVATE_KEYS: &[&str] = &[
    "dns-override",
    "inspect",
    "inspect-port",
    "system-proxy",
    "gateway",
    "selected-proxy",
    "user-rules",
];

/// Strip Luzeflow-private top-level keys before handing YAML to the Clash Meta sidecar.
///
/// The input is only read; overlay and subscription files are never written back.
pub fn strip_private_keys(runtime_yaml: &str) -> Result<String, OverlayError> {
    let mut mapping = parse_mapping(
        runtime_yaml,
        OverlayError::Parse("runtime YAML is not a mapping".into()),
    )?;
    mapping.retain(|key, _| !PRIVATE_KEYS.contains(&key.as_str()));
    serde_yaml_ng::to_string(&Value::Mapping(mapping_from(mapping)))
        .map_err(|err| OverlayError::Serialize(err.to_string()))
}

pub(crate) fn parse_mapping(
    yaml: &str,
    not_mapping: OverlayError,
) -> Result<IndexMap<String, Value>, OverlayError> {
    if yaml.trim().is_empty() {
        return Ok(IndexMap::new());
    }
    let value: Value =
        serde_yaml_ng::from_str(yaml).map_err(|err| OverlayError::Parse(err.to_string()))?;
    match value {
        Value::Mapping(map) => {
            let mut out = IndexMap::new();
            for (key, val) in map {
                let key = key
                    .as_str()
                    .ok_or_else(|| OverlayError::Parse("mapping key is not a string".into()))?
                    .to_string();
                out.insert(key, val);
            }
            Ok(out)
        }
        Value::Null => Ok(IndexMap::new()),
        _ => Err(not_mapping),
    }
}

fn mapping_from(merged: IndexMap<String, Value>) -> Mapping {
    let mut mapping = Mapping::new();
    for (key, value) in merged {
        mapping.insert(Value::String(key), value);
    }
    mapping
}

fn required_port(merged: &IndexMap<String, Value>, key: &'static str) -> Result<u16, OverlayError> {
    let value = merged.get(key).ok_or(OverlayError::InvalidPort { key })?;
    value_as_u16(value).ok_or(OverlayError::InvalidPort { key })
}

fn controller_port(merged: &IndexMap<String, Value>, default: u16) -> Result<u16, OverlayError> {
    match merged.get("external-controller") {
        None => Ok(default),
        Some(Value::Number(num)) => {
            num.as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .ok_or(OverlayError::InvalidPort {
                    key: "external-controller",
                })
        }
        Some(Value::String(raw)) => parse_controller_port(raw, default),
        Some(_) => Err(OverlayError::InvalidPort {
            key: "external-controller",
        }),
    }
}

fn parse_controller_port(raw: &str, default: u16) -> Result<u16, OverlayError> {
    match raw.rsplit(':').next() {
        None | Some("") => Ok(default),
        Some(port) => port.parse::<u16>().map_err(|_| OverlayError::InvalidPort {
            key: "external-controller",
        }),
    }
}

fn value_as_u16(value: &Value) -> Option<u16> {
    match value {
        Value::Number(num) => num.as_u64().and_then(|n| u16::try_from(n).ok()),
        Value::String(raw) => raw.parse().ok(),
        _ => None,
    }
}
