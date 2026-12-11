//! Loopback control plane for Luzeflow.
//!
//! Serves the desktop workbench and configuration API on `127.0.0.1:9780`.

mod gateway;
mod http;
mod state;
mod workbench;

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use axum::extract::Request;
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::{Json, Router};
use tokio::net::TcpListener;

#[cfg(target_os = "macos")]
pub use gateway::run_helper;
pub use state::AppState;

pub const DEFAULT_LISTEN_HOST: Ipv4Addr = Ipv4Addr::LOCALHOST;
pub const DEFAULT_LISTEN_PORT: u16 = 9780;
pub const KERNEL_PRODUCT_NAME: &str = "Clash Meta";

#[derive(Debug, Clone)]
pub struct ControlPlaneConfig {
    pub listen_addr: SocketAddr,
    pub data_dir: PathBuf,
    pub ca_trusted: bool,
}

impl ControlPlaneConfig {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            listen_addr: default_listen_addr(),
            data_dir,
            ca_trusted: false,
        }
    }
}

pub fn default_listen_addr() -> SocketAddr {
    SocketAddr::from((DEFAULT_LISTEN_HOST, DEFAULT_LISTEN_PORT))
}

#[derive(Debug, thiserror::Error)]
pub enum ControlPlaneError {
    #[error("control plane must bind 127.0.0.1")]
    ListenNotLoopback,
    #[error("port_in_use")]
    PortInUse,
    #[error("failed to bind {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Conflict(String),
}

pub struct ControlPlane {
    listener: TcpListener,
    app: Router,
    gateway: Option<gateway::Service>,
    workbench: Option<workbench::Lifetime>,
}

impl ControlPlane {
    pub async fn bind(config: ControlPlaneConfig) -> Result<Self, ControlPlaneError> {
        let listener = bind_listener(config.listen_addr).await?;
        let state = AppState::open_with_ca(config.data_dir, config.ca_trusted)?;
        Ok(Self {
            listener,
            app: http::router(state),
            gateway: None,
            workbench: None,
        })
    }

    pub async fn bind_workbench(
        config: ControlPlaneConfig,
        kernel: PathBuf,
        token: String,
    ) -> Result<Self, ControlPlaneError> {
        let listener = bind_desktop_listener(config.listen_addr, &token).await?;
        let (app, gateway, workbench) = workbench::router(config.data_dir, kernel, token)?;
        Ok(Self {
            listener,
            app,
            gateway: Some(gateway),
            workbench: Some(workbench),
        })
    }

    pub async fn bind_gateway(
        config: ControlPlaneConfig,
        token: String,
    ) -> Result<Self, ControlPlaneError> {
        let listener = bind_desktop_listener(config.listen_addr, &token).await?;
        let gateway = gateway::Service::new(AppState::open(config.data_dir)?);
        let bearer = format!("Bearer {token}");
        let app = gateway.router().route_layer(middleware::from_fn(
            move |request: Request, next: Next| {
                let authorized = request
                    .headers()
                    .get(header::AUTHORIZATION)
                    .is_some_and(|value| value.as_bytes() == bearer.as_bytes());
                async move {
                    if authorized {
                        next.run(request).await
                    } else {
                        (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({"message": "桌面会话已失效"})),
                        )
                            .into_response()
                    }
                }
            },
        ));
        Ok(Self {
            listener,
            app,
            gateway: Some(gateway),
            workbench: None,
        })
    }

    pub fn listen_addr(&self) -> SocketAddr {
        self.listener
            .local_addr()
            .expect("listener is bound to a local address")
    }

    pub async fn serve(self) -> Result<(), std::io::Error> {
        self.serve_until(std::future::pending::<()>()).await
    }

    pub async fn serve_until(
        self,
        shutdown: impl Future<Output = ()>,
    ) -> Result<(), std::io::Error> {
        let result = tokio::select! {
            result = axum::serve(self.listener, self.app) => result,
            _ = shutdown => Ok(()),
        };
        if let Some(gateway) = self.gateway {
            gateway.shutdown().await;
        }
        if let Some(workbench) = self.workbench {
            workbench.shutdown().await?;
        }
        result
    }
}

async fn bind_desktop_listener(
    address: SocketAddr,
    token: &str,
) -> Result<TcpListener, ControlPlaneError> {
    if uuid::Uuid::parse_str(token).is_err() {
        return Err(ControlPlaneError::Storage("桌面会话令牌无效".into()));
    }
    bind_listener(address).await
}

async fn bind_listener(address: SocketAddr) -> Result<TcpListener, ControlPlaneError> {
    if address.ip() != DEFAULT_LISTEN_HOST {
        return Err(ControlPlaneError::ListenNotLoopback);
    }
    TcpListener::bind(address)
        .await
        .map_err(|source| map_bind_error(address, source))
}

pub async fn serve(config: ControlPlaneConfig) -> Result<(), ControlPlaneError> {
    ControlPlane::bind(config)
        .await?
        .serve()
        .await
        .map_err(|source| ControlPlaneError::Storage(source.to_string()))
}

fn map_bind_error(addr: SocketAddr, source: std::io::Error) -> ControlPlaneError {
    if source.kind() == std::io::ErrorKind::AddrInUse {
        ControlPlaneError::PortInUse
    } else {
        ControlPlaneError::Bind { addr, source }
    }
}

#[cfg(test)]
mod gateway_session_tests {
    use super::*;

    #[tokio::test]
    async fn gateway_only_requires_the_desktop_token_and_exposes_only_gateway() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = ControlPlaneConfig::new(dir.path().to_owned());
        config.listen_addr.set_port(0);
        assert!(ControlPlane::bind_gateway(config.clone(), String::new())
            .await
            .is_err());
        let token = uuid::Uuid::new_v4().to_string();
        let plane = ControlPlane::bind_gateway(config, token.clone())
            .await
            .unwrap();
        let url = format!("http://{}", plane.listen_addr());
        let (close, closed) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(plane.serve_until(async {
            let _ = closed.await;
        }));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let gateway = format!("{url}/gateway");
        for request in [
            client.get(&gateway),
            client.put(&gateway).bearer_auth("other"),
        ] {
            assert_eq!(
                request.send().await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        // Invalid input exercises the authenticated handler before it contacts the helper.
        let response = client.put(&gateway).bearer_auth(&token)
            .json(&serde_json::json!({"enabled": true, "interfaceName": "", "subnet": "192.168.55.0/24"}))
            .send().await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response.json::<serde_json::Value>().await.unwrap()["message"],
            "interface_required"
        );
        for path in ["/workbench", "/config"] {
            assert_eq!(
                client
                    .get(format!("{url}{path}"))
                    .bearer_auth(&token)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::NOT_FOUND
            );
        }
        close.send(()).unwrap();
        server.await.unwrap().unwrap();
    }
}
