//! P9 manual DHCP gateway policy. No pf / DHCP I/O.

pub const DEFAULT_SUBNET: &str = "192.168.55.0/24";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GatewayError {
    #[error("interface_required")]
    InterfaceRequired,
    #[error("subnet_unsupported")]
    SubnetUnsupported,
    #[error("helper_failed")]
    HelperFailed,
}

pub fn validate(enabled: bool, interface_name: &str, subnet: &str) -> Result<(), GatewayError> {
    if subnet != DEFAULT_SUBNET {
        return Err(GatewayError::SubnetUnsupported);
    }
    if enabled && interface_name.trim().is_empty() {
        return Err(GatewayError::InterfaceRequired);
    }
    Ok(())
}

pub fn enable(helper_ok: bool) -> Result<bool, GatewayError> {
    if helper_ok {
        Ok(true)
    } else {
        Err(GatewayError::HelperFailed)
    }
}

pub fn overlay_enabled_after_helper_failure() -> bool {
    false
}

pub fn forbids_bridge0() -> bool {
    true
}

pub fn forbids_internet_sharing() -> bool {
    true
}

pub fn forbids_wifi_ap() -> bool {
    true
}
