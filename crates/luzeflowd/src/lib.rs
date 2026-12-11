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

use axum::Router;
use tokio::net::TcpListener;

pub use state::AppState;
#[cfg(target_os = "macos")]
pub use gateway::run_helper;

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
        if uuid::Uuid::parse_str(&token).is_err() {
            return Err(ControlPlaneError::Storage("桌面会话令牌无效".into()));
        }
        let listener = bind_listener(config.listen_addr).await?;
        let (app, gateway, workbench) = workbench::router(config.data_dir, kernel, token)?;
        Ok(Self { listener, app, gateway: Some(gateway), workbench: Some(workbench) })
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
