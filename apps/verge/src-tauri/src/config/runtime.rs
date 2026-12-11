use anyhow::{Result, anyhow, ensure};
use serde_yaml_ng::{Mapping, Value};
use smartstring::alias::String;
use std::collections::{HashMap, HashSet};

use crate::enhance::field::use_keys;

const PATCH_CONFIG_INNER: [&str; 5] = ["allow-lan", "ipv6", "log-level", "unified-delay", "tunnels"];

#[derive(Default, Clone)]
pub struct IRuntime {
    pub config: Option<Mapping>,
    pub(crate) dns_override: Option<super::dns::DnsOverrideState>,
    // Keys seen in the profile pipeline, including merge and script output.
    pub exists_keys: HashSet<String>,
    // TODO 或许可以用 FixMap 来存储以提升效率
    pub chain_logs: HashMap<String, Vec<(String, String)>>,
    // Restore subscription-provided dialers when the runtime chain is replaced or cleared.
    pub(crate) original_chain_dialers: HashMap<String, Option<Value>>,
}

impl IRuntime {
    #[inline]
    pub fn patch_config(&mut self, patch: &Mapping) {
        let config = if let Some(config) = self.config.as_mut() {
            config
        } else {
            return;
        };

        for key in PATCH_CONFIG_INNER.iter() {
            if let Some(value) = patch.get(key) {
                config.insert((*key).into(), value.clone());
            }
        }

        let Some(patch_tun) = patch.get("tun") else {
            return;
        };

        let tun_key = Value::from("tun");
        if !matches!(config.get(&tun_key), Some(Value::Mapping(_))) {
            config.insert(tun_key.clone(), Value::Mapping(Mapping::new()));
        }

        if let (Some(patch_tun_mapping), Some(Value::Mapping(tun))) = (patch_tun.as_mapping(), config.get_mut(&tun_key))
        {
            for key in use_keys(patch_tun_mapping) {
                if let Some(value) = patch_tun_mapping.get(key.as_str()) {
                    tun.insert(Value::from(key.as_str()), value.clone());
                }
            }
        }
    }

    pub fn proxy_chain_from_exit(&self, exit: &str) -> Result<Vec<&Value>> {
        let proxies = self
            .config
            .as_ref()
            .and_then(|c| c.get("proxies"))
            .and_then(Value::as_sequence);
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut next = exit;
        while let Some(proxy) =
            proxies.and_then(|p| p.iter().find(|p| p.get("name").and_then(Value::as_str) == Some(next)))
        {
            ensure!(visited.insert(next), "代理链在节点 {next} 形成循环");
            chain.push(proxy);
            match proxy.get("dialer-proxy").and_then(Value::as_str) {
                Some(dialer) => next = dialer,
                None => {
                    if chain.len() < 2 {
                        chain.clear();
                    }
                    chain.reverse();
                    return Ok(chain);
                }
            }
        }
        ensure!(chain.is_empty(), "找不到代理链节点 {next}");
        Ok(chain)
    }

    pub fn update_proxy_chain_config(&mut self, chain: Option<&[String]>) -> Result<()> {
        if chain.is_none() && self.original_chain_dialers.is_empty() {
            return Ok(());
        }
        let proxies = self
            .config
            .as_mut()
            .and_then(|c| c.get_mut("proxies"))
            .and_then(Value::as_sequence_mut)
            .ok_or_else(|| anyhow!("当前配置缺少可编辑的代理节点"))?;
        let mut nodes: HashMap<String, &mut Mapping> = proxies
            .iter_mut()
            .filter_map(|proxy| {
                let node = proxy.as_mapping_mut()?;
                Some((String::from(node.get("name")?.as_str()?), node))
            })
            .collect();
        if let Some(chain) = chain {
            ensure!(chain.len() >= 2, "代理链至少需要两个节点");
            let mut seen = HashSet::new();
            for name in chain {
                ensure!(seen.insert(name), "代理链节点重复：{name}");
                ensure!(nodes.contains_key(name), "当前配置的 proxies 中找不到节点 {name}");
            }
        }
        for (name, original) in self.original_chain_dialers.drain() {
            if let Some(node) = nodes.get_mut(&name) {
                node.remove("dialer-proxy");
                if let Some(dialer) = original {
                    node.insert("dialer-proxy".into(), dialer);
                }
            }
        }
        let mut previous: Option<&String> = None;
        for name in chain.unwrap_or_default() {
            if let Some(node) = nodes.get_mut(name) {
                self.original_chain_dialers
                    .insert(name.clone(), node.remove("dialer-proxy"));
                if let Some(dialer) = previous {
                    node.insert("dialer-proxy".into(), dialer.as_str().into());
                }
            }
            previous = Some(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod proxy_chain_tests {
    use super::*;

    #[test]
    fn replace_and_clear_restore_the_subscription_dialers() -> Result<()> {
        let config: Mapping = serde_yaml_ng::from_str(
            "proxies: [{name: C}, {name: B, dialer-proxy: X}, {name: A, dialer-proxy: X}, {name: X}, {name: Y, dialer-proxy: X}]",
        )?;
        let mut runtime = IRuntime {
            config: Some(config.clone()),
            ..Default::default()
        };
        runtime.update_proxy_chain_config(Some(&["A".into(), "B".into(), "C".into()]))?;
        let path = |runtime: &IRuntime, exit: &str| -> Result<Vec<std::string::String>> {
            Ok(runtime
                .proxy_chain_from_exit(exit)?
                .iter()
                .filter_map(|p| p["name"].as_str().map(str::to_owned))
                .collect())
        };
        assert_eq!(path(&runtime, "C")?, ["A", "B", "C"]);
        assert_eq!(path(&runtime, "Y")?, ["X", "Y"]);
        let applied = runtime.config.clone();
        for invalid in [
            vec!["A".into()],
            vec!["A".into(), "A".into()],
            vec!["A".into(), "missing".into()],
        ] {
            assert!(runtime.update_proxy_chain_config(Some(&invalid)).is_err());
            assert_eq!(runtime.config, applied);
        }
        runtime.update_proxy_chain_config(Some(&["B".into(), "C".into()]))?;
        assert_eq!(path(&runtime, "C")?, ["B", "C"]);
        assert_eq!(path(&runtime, "A")?, ["X", "A"]);
        runtime.update_proxy_chain_config(None)?;
        runtime.update_proxy_chain_config(None)?;
        assert_eq!(runtime.config, Some(config));
        Ok(())
    }

    #[test]
    fn reading_a_broken_or_circular_chain_returns_an_error() -> Result<()> {
        let runtime = IRuntime {
            config: Some(serde_yaml_ng::from_str(
                "proxies: [{name: A, dialer-proxy: A}, {name: B, dialer-proxy: missing}]",
            )?),
            ..Default::default()
        };
        assert!(runtime.proxy_chain_from_exit("A").is_err());
        assert!(runtime.proxy_chain_from_exit("B").is_err());
        assert!(runtime.proxy_chain_from_exit("removed")?.is_empty());
        Ok(())
    }
}
