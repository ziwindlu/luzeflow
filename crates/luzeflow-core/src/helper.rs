//! Shared helper allowlist for P5 / P9. No launchd I/O.

pub const ALLOWED: &[&str] = &[
    "list_interfaces",
    "set_system_proxy",
    "restore_system_proxy",
    "enable_gateway",
    "disable_gateway",
    "status",
];

pub const FORBIDDEN: &[&str] = &[
    "execute_shell",
    "write_arbitrary_pf",
    "create_bridge0",
    "internet_sharing",
    "wifi_ap",
];

pub fn is_allowed(action: &str) -> bool {
    ALLOWED.contains(&action)
}

pub fn is_forbidden(action: &str) -> bool {
    FORBIDDEN.contains(&action) || !is_allowed(action)
}
