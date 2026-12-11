//! P13 shutdown order and crash-recovery flags. No live helper calls.

pub const ORDER: &[&str] = &[
    "stop_gateway",
    "restore_system_proxy",
    "stop_tun",
    "stop_inspect",
    "stop_sidecar",
    "persist_overlay",
    "exit",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Residuals {
    pub system_proxy: bool,
    pub pf: bool,
    pub dhcp: bool,
}

impl Residuals {
    pub fn needs_recovery(self) -> bool {
        self.system_proxy || self.pf || self.dhcp
    }
}

pub fn may_pretend_closed_after_failure() -> bool {
    false
}
