//! Pure helpers for Luzeflow overlay merge, rewrite matching, and spec policy.
//!
//! This crate must stay free of network, Clash Meta sidecar, and helper I/O.

pub mod control;
pub mod first_launch;
pub mod gateway;
pub mod helper;
pub mod inspect;
pub mod mcp;
pub mod nodes;
pub mod overlay;
pub mod privacy;
pub mod rewrite;
pub mod shutdown;
pub mod subscription;
pub mod system_proxy;
pub mod tun;

pub use overlay::{merge_overlay, strip_private_keys, DefaultPorts, OverlayError, RuntimeConfig};
pub use rewrite::{
    apply_rewrites, HeaderMatch, RewriteAction, RewriteError, RewriteRequest, RewriteResult,
    RewriteRule, DEFAULT_MAX_BODY_BYTES,
};
