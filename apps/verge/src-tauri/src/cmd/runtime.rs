use super::CmdResult;
use crate::{cmd::StringifyErr as _, config::Config, core::CoreManager, utils::yaml_emitter};
use anyhow::{Context as _, anyhow};
use serde_yaml_ng::Mapping;
use smartstring::alias::String;
use std::collections::HashMap;

#[tauri::command]
pub async fn get_runtime_config() -> CmdResult<Option<Mapping>> {
    Ok(Config::runtime().await.latest_arc().config.clone())
}

#[tauri::command]
pub async fn get_runtime_yaml() -> CmdResult<String> {
    let runtime = Config::runtime().await;
    let runtime = runtime.latest_arc();

    let config = runtime.config.as_ref();
    config
        .ok_or_else(|| anyhow!("failed to parse config to yaml file"))
        .and_then(|config| {
            yaml_emitter::to_mihomo_config_string(config)
                .context("failed to convert config to yaml")
                .map(|s| s.into())
        })
        .stringify_err()
}

#[tauri::command]
pub async fn get_runtime_logs() -> CmdResult<HashMap<String, Vec<(String, String)>>> {
    Ok(Config::runtime().await.latest_arc().chain_logs.clone())
}

#[tauri::command]
pub async fn get_runtime_proxy_chain_config(proxy_chain_exit_node: String) -> CmdResult<String> {
    let runtime = Config::runtime().await;
    let runtime = runtime.latest_arc();

    let chain = runtime.proxy_chain_from_exit(&proxy_chain_exit_node).stringify_err()?;
    yaml_emitter::to_mihomo_config_string(&HashMap::from([("proxies", chain)]))
        .context("YAML generation failed")
        .map(Into::into)
        .stringify_err()
}

#[tauri::command]
pub async fn update_proxy_chain_config_in_runtime(proxy_chain_config: Option<Vec<String>>) -> CmdResult<()> {
    let outcome = CoreManager::global()
        .update_runtime_config(|d| d.update_proxy_chain_config(proxy_chain_config.as_deref()))
        .await
        .stringify_err()?;
    if outcome.is_valid() {
        Ok(())
    } else {
        Err(outcome.to_string().into())
    }
}
