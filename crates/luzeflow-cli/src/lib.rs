//! CLI crate. The binary lands later; request construction is unit-tested now.

pub use luzeflow_core::{merge_overlay, DefaultPorts};

pub const CONTROL_PLANE_HOST: &str = "127.0.0.1";
pub const CONTROL_PLANE_PORT: u16 = 9780;

pub fn control_plane_addr() -> String {
    format!("{CONTROL_PLANE_HOST}:{CONTROL_PLANE_PORT}")
}

pub fn default_base_url() -> String {
    format!("http://{CONTROL_PLANE_HOST}:{CONTROL_PLANE_PORT}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Health,
    Version,
    ConfigGet,
    ConfigPut,
    InspectGet,
    InspectSet,
    GatewayGet,
    GatewaySet,
}

impl Command {
    pub fn parse(args: &[&str]) -> Option<Self> {
        match args {
            ["health"] => Some(Self::Health),
            ["version"] => Some(Self::Version),
            ["config", "get"] => Some(Self::ConfigGet),
            ["config", "put"] => Some(Self::ConfigPut),
            ["inspect", "get"] => Some(Self::InspectGet),
            ["inspect", "set"] => Some(Self::InspectSet),
            ["gateway", "get"] => Some(Self::GatewayGet),
            ["gateway", "set"] => Some(Self::GatewaySet),
            _ => None,
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Health => "/health",
            Self::Version => "/version",
            Self::ConfigGet | Self::ConfigPut => "/config",
            Self::InspectGet | Self::InspectSet => "/inspect",
            Self::GatewayGet | Self::GatewaySet => "/gateway",
        }
    }

    pub fn method(self) -> &'static str {
        match self {
            Self::Health
            | Self::Version
            | Self::ConfigGet
            | Self::InspectGet
            | Self::GatewayGet => "GET",
            Self::ConfigPut | Self::InspectSet | Self::GatewaySet => "PUT",
        }
    }
}

pub fn exit_code(control_plane_reachable: bool, http_status: Option<u16>) -> i32 {
    if !control_plane_reachable {
        return 1;
    }
    match http_status {
        Some(200) => 0,
        Some(400 | 409) => 1,
        Some(_) => 1,
        None => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::{control_plane_addr, default_base_url, exit_code, Command};

    #[test]
    fn control_plane_is_loopback() {
        assert_eq!(control_plane_addr(), "127.0.0.1:9780");
        assert_eq!(default_base_url(), "http://127.0.0.1:9780");
    }

    #[test]
    fn subcommands_map_to_openapi_paths() {
        assert_eq!(Command::parse(&["health"]).unwrap().path(), "/health");
        assert_eq!(Command::parse(&["version"]).unwrap().path(), "/version");
        assert_eq!(Command::parse(&["config", "get"]).unwrap().method(), "GET");
        assert_eq!(Command::parse(&["config", "put"]).unwrap().method(), "PUT");
        assert_eq!(
            Command::parse(&["inspect", "set"]).unwrap().path(),
            "/inspect"
        );
        assert_eq!(
            Command::parse(&["gateway", "set"]).unwrap().path(),
            "/gateway"
        );
        assert!(Command::parse(&["sidecar"]).is_none());
    }

    #[test]
    fn unreachable_or_client_error_is_nonzero() {
        assert_eq!(exit_code(false, None), 1);
        assert_eq!(exit_code(true, Some(200)), 0);
        assert_eq!(exit_code(true, Some(400)), 1);
        assert_eq!(exit_code(true, Some(409)), 1);
    }
}
