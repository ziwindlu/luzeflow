//! Explicit changes to the node operated by the local Tailscale CLI.
use super::{find_cli, read_status, run_cli, BackendState, CliError, EXIT_CHANGE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, net::IpAddr, path::Path};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Published {
    node: String,
    exit: bool,
    exit_approved: bool,
    routes: Vec<String>,
    services: Vec<Endpoint>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    service: String,
    https: bool,
    port: u16,
    backend: Option<u16>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    Routes { exit: bool, routes: Vec<String> },
    Serve { endpoint: Endpoint, enabled: bool },
}

#[derive(Deserialize)]
struct Preferences {
    #[serde(rename = "AdvertiseRoutes")]
    routes: Option<Vec<String>>,
}

fn endpoints(value: &Value) -> Vec<Endpoint> {
    let mut result = Vec::new();
    let mut collect = |service: &str, config: &Value| {
        let Some(ports) = config["TCP"].as_object() else {
            return;
        };
        for (port, entry) in ports {
            let Ok(number) = port.parse::<u16>() else {
                continue;
            };
            let suffix = format!(":{port}");
            let mut web = config["Web"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(host, _)| host.ends_with(&suffix));
            let https = entry["HTTPS"] == true;
            let backend = web.next().and_then(|(_, host)| {
                let handlers = host["Handlers"].as_object()?;
                if handlers.len() != 1 || web.next().is_some() || (!https && entry["HTTP"] != true)
                {
                    return None;
                }
                let proxy = handlers.get("/")?.get("Proxy")?.as_str()?;
                proxy
                    .trim_end_matches('/')
                    .strip_prefix("http://127.0.0.1:")?
                    .parse()
                    .ok()
            });
            result.push(Endpoint {
                service: service.to_string(),
                https,
                port: number,
                backend,
            });
        }
    };
    collect("", value);
    if let Some(services) = value["Services"].as_object() {
        for (name, config) in services {
            collect(name, config);
        }
    }
    result.sort_by(|a, b| (&a.service, a.port).cmp(&(&b.service, b.port)));
    result
}

async fn inspect(cli: &Path) -> Result<Published, String> {
    let (state, prefs, serve) = tokio::try_join!(
        read_status(cli),
        run_cli(cli, &["debug", "prefs"]),
        run_cli(cli, &["serve", "status", "--json"])
    )
    .map_err(CliError::message)?;
    if state.backend_state != BackendState::Running {
        return Err("请先连接 Tailscale。".into());
    }
    let peer = state.local.ok_or("无法确认本机 Tailscale 身份。")?;
    let preferences: Preferences =
        serde_json::from_slice(&prefs).map_err(|_| "无法读取发布的路由。")?;
    let serve: Value = serde_json::from_slice(&serve).map_err(|_| "无法读取 Serve 配置。")?;
    let mut routes = preferences.routes.unwrap_or_default();
    let exit = routes
        .iter()
        .any(|route| route == "0.0.0.0/0" || route == "::/0");
    routes.retain(|route| route != "0.0.0.0/0" && route != "::/0");
    routes.sort();
    Ok(Published {
        node: peer.id.ok_or("无法确认本机节点 ID。")?,
        exit,
        exit_approved: peer.exit_node_option.unwrap_or_default(),
        routes,
        services: endpoints(&serve),
    })
}

fn valid_subnet(cidr: &str) -> bool {
    let Some((address, prefix)) = cidr.split_once('/') else {
        return false;
    };
    let (Ok(ip), Ok(bits)) = (address.parse::<IpAddr>(), prefix.parse::<u32>()) else {
        return false;
    };
    if bits == 0 || cidr != format!("{ip}/{bits}") {
        return false;
    }
    match ip {
        IpAddr::V4(ip) => bits <= 32 && u32::from(ip).trailing_zeros() >= 32 - bits,
        IpAddr::V6(ip) => bits <= 128 && u128::from(ip).trailing_zeros() >= 128 - bits,
    }
}

impl Change {
    fn command(&self, before: &Published) -> Result<Vec<String>, String> {
        match self {
            Self::Routes { exit, routes } => {
                if routes.iter().any(|s| !valid_subnet(s))
                    || routes.iter().collect::<BTreeSet<_>>().len() != routes.len()
                {
                    return Err(
                        "请使用无重复的 IPv4 或 IPv6 子网 CIDR，默认路由由出口开关管理。".into(),
                    );
                }
                Ok(vec![
                    "set".into(),
                    format!("--advertise-exit-node={exit}"),
                    format!("--advertise-routes={}", routes.join(",")),
                ])
            }
            Self::Serve { endpoint, enabled } => {
                let service = &endpoint.service;
                let backend = endpoint
                    .backend
                    .filter(|port| *port > 0)
                    .ok_or("请指定本机 HTTP 服务端口。")?;
                if endpoint.port == 0
                    || (!service.is_empty()
                        && !service.strip_prefix("svc:").is_some_and(|s| {
                            (1..=63).contains(&s.len())
                                && !s.starts_with('-')
                                && !s.ends_with('-')
                                && s.bytes().all(|c| {
                                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'
                                })
                        }))
                {
                    return Err("请检查服务端口和 svc: 服务名。".into());
                }
                let existing = before
                    .services
                    .iter()
                    .find(|e| e.service == *service && e.port == endpoint.port);
                if (*enabled && existing.is_some()) || (!enabled && existing != Some(endpoint)) {
                    return Err("该端口已被占用或服务配置已变化，请刷新。".into());
                }
                let protocol = if endpoint.https { "https" } else { "http" };
                let mut args = vec![
                    "serve".into(),
                    "--bg".into(),
                    format!("--{protocol}={}", endpoint.port),
                ];
                if !service.is_empty() {
                    args.push(format!("--service={service}"));
                }
                args.push(if *enabled {
                    format!("http://127.0.0.1:{backend}")
                } else {
                    "off".into()
                });
                Ok(args)
            }
        }
    }

    fn matches(&self, after: &Published) -> bool {
        match self {
            Self::Routes { exit, routes } => {
                *exit == after.exit
                    && routes.iter().collect::<BTreeSet<_>>() == after.routes.iter().collect()
            }
            Self::Serve { enabled, endpoint } => {
                if *enabled {
                    after.services.contains(endpoint)
                } else {
                    !after
                        .services
                        .iter()
                        .any(|e| e.service == endpoint.service && e.port == endpoint.port)
                }
            }
        }
    }
}

pub async fn publishing(
    change: Option<Change>,
    expected: Option<Published>,
) -> Result<Published, String> {
    let _change = EXIT_CHANGE.lock().await;
    let cli = find_cli().map_err(CliError::message)?;
    publish_with_cli(&cli, change, expected).await
}

async fn publish_with_cli(
    cli: &Path,
    change: Option<Change>,
    expected: Option<Published>,
) -> Result<Published, String> {
    let before = inspect(cli).await?;
    let Some(change) = change else {
        return Ok(before);
    };
    if expected.as_ref() != Some(&before) {
        return Err("系统 Tailscale 配置已变化，请刷新后重试。".into());
    }
    let args = change.command(&before)?;
    let argv: Vec<_> = args.iter().map(String::as_str).collect();
    let result = run_cli(cli, &argv).await;
    let after = inspect(cli)
        .await
        .map_err(|_| "已提交发布操作，无法确认结果，请刷新。")?;
    if before.node != after.node || !change.matches(&after) {
        return Err(match result {
            Ok(_) => "系统回读与发布请求不一致，请刷新。".into(),
            Err(e) => format!("发布未确认，请核对 CLI 操作权限和服务审批。{}", e.message()),
        });
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Published {
        Published {
            node: "mini".into(),
            exit: false,
            exit_approved: false,
            routes: vec![],
            services: vec![],
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn verifies_cli_readback_and_rejects_stale_node_settings() {
        use std::{fs, os::unix::fs::PermissionsExt};
        if unsafe { libc::getuid() == 0 || libc::getuid() != libc::geteuid() } {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let cli = temp.path().join("tailscale");
        fs::write(&cli,r#"#!/bin/sh
case "$*" in
  'status --json') echo '{"BackendState":"Running","Self":{"ID":"mini","ExitNodeOption":false}}' ;;
  'debug prefs') /bin/cat "$0.prefs" ;;
  'serve status --json') echo '{}' ;;
  'set --advertise-exit-node=true --advertise-routes=10.2.0.0/16') echo '{"AdvertiseRoutes":["0.0.0.0/0","::/0","10.2.0.0/16"]}' > "$0.prefs" ;;
  'set --advertise-exit-node=false --advertise-routes=') exit 0 ;;
  *) exit 1 ;;
esac
"#).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(cli.with_extension("prefs"), br#"{"AdvertiseRoutes":null}"#).unwrap();
        let before = publish_with_cli(&cli, None, None).await.unwrap();
        let change = Change::Routes {
            exit: true,
            routes: vec!["10.2.0.0/16".into()],
        };
        let after = publish_with_cli(&cli, Some(change), Some(before.clone()))
            .await
            .unwrap();
        assert!(after.exit && !after.exit_approved);
        assert_eq!(after.routes, ["10.2.0.0/16"]);
        let stop = || {
            Some(Change::Routes {
                exit: false,
                routes: vec![],
            })
        };
        assert!(publish_with_cli(&cli, stop(), Some(before))
            .await
            .unwrap_err()
            .contains("已变化"));
        assert!(publish_with_cli(&cli, stop(), Some(after))
            .await
            .unwrap_err()
            .contains("不一致"));
    }

    #[test]
    fn advertises_typed_subnets_and_keeps_default_routes_separate() {
        for bad in [
            "0.0.0.0/0",
            "::/0",
            "10.2.0.1/16",
            "10.2.0.0/33",
            "--exit-node=x",
            "fd00::1/48",
        ] {
            assert!(!valid_subnet(bad))
        }
        let change = Change::Routes {
            exit: true,
            routes: vec!["10.2.0.0/16".into(), "fd00::/48".into()],
        };
        assert_eq!(
            change.command(&sample()).unwrap(),
            [
                "set",
                "--advertise-exit-node=true",
                "--advertise-routes=10.2.0.0/16,fd00::/48"
            ]
        );
    }
    #[test]
    fn only_removes_the_exact_loopback_endpoint() {
        let mut state = sample();
        state.services = endpoints(
            &serde_json::json!({"Services":{"svc:msg":{"TCP":{"443":{"HTTPS":true}},"Web":{"msg.test:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:11451"}}}}}}}),
        );
        let endpoint = state.services[0].clone();
        assert_eq!(endpoint.backend, Some(11451));
        assert!(Change::Serve {
            endpoint: endpoint.clone(),
            enabled: true
        }
        .command(&state)
        .is_err());
        let change = Change::Serve {
            endpoint,
            enabled: false,
        };
        assert_eq!(
            change.command(&state).unwrap(),
            ["serve", "--bg", "--https=443", "--service=svc:msg", "off"]
        );
        assert!(change.command(&sample()).is_err());
    }
}
