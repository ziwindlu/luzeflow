//! P10 control-plane constants.

use std::net::IpAddr;

pub const HOST: &str = "127.0.0.1";
pub const PORT: u16 = 9780;
pub const DEFAULT_MIXED_PORT: u16 = 7890;
pub const DEFAULT_KERNEL_API_PORT: u16 = 9090;
pub const DEFAULT_INSPECT_PORT: u16 = 9782;

pub const ERROR_INVALID_OVERLAY: &str = "invalid_overlay";
pub const ERROR_SUBSCRIPTION_NOT_MAPPING: &str = "subscription_not_mapping";
pub const ERROR_CA_NOT_TRUSTED: &str = "ca_not_trusted";
pub const ERROR_INTERFACE_REQUIRED: &str = "interface_required";
pub const ERROR_SUBNET_UNSUPPORTED: &str = "subnet_unsupported";
pub const ERROR_HELPER_FAILED: &str = "helper_failed";
pub const ERROR_PORT_IN_USE: &str = "port_in_use";
pub const ERROR_KERNEL_UNAVAILABLE: &str = "kernel_unavailable";

pub fn is_loopback(ip: IpAddr) -> bool {
    ip.is_loopback()
}
