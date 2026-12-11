//! P3 nodes and mode live in overlay, not in the subscription file.

use serde_yaml_ng::Value;

use crate::overlay::OverlayError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyMode {
    Rule,
    Global,
    Direct,
}

impl ProxyMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "rule" => Some(Self::Rule),
            "global" => Some(Self::Global),
            "direct" => Some(Self::Direct),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }
}

pub fn proxy_names(yaml: &str) -> Result<Vec<String>, OverlayError> {
    let value: Value = if yaml.trim().is_empty() {
        Value::Mapping(serde_yaml_ng::Mapping::new())
    } else {
        serde_yaml_ng::from_str(yaml).map_err(|err| OverlayError::Parse(err.to_string()))?
    };
    let mapping = match value {
        Value::Mapping(map) => map,
        _ => return Err(OverlayError::SubscriptionNotMapping),
    };
    let Some(proxies) = mapping.get(Value::String("proxies".into())) else {
        return Ok(Vec::new());
    };
    let Value::Sequence(items) = proxies else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for item in items {
        if let Value::Mapping(proxy) = item {
            if let Some(Value::String(name)) = proxy.get(Value::String("name".into())) {
                names.push(name.clone());
            }
        }
    }
    Ok(names)
}
