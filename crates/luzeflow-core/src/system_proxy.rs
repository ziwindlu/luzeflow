//! P5 system-proxy policy. No `networksetup` / helper I/O.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemProxyState {
    Off,
    Applying,
    On,
    Restoring,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SystemProxyError {
    #[error("helper_failed")]
    HelperFailed,
}

pub fn proxy_target(
    inspect_enabled: bool,
    mixed_port: u16,
    inspect_port: u16,
) -> (&'static str, u16) {
    if inspect_enabled {
        ("127.0.0.1", inspect_port)
    } else {
        ("127.0.0.1", mixed_port)
    }
}

pub fn enable(helper_ok: bool) -> Result<SystemProxyState, SystemProxyError> {
    if helper_ok {
        Ok(SystemProxyState::On)
    } else {
        Err(SystemProxyError::HelperFailed)
    }
}

pub fn disable(helper_ok: bool) -> Result<SystemProxyState, SystemProxyError> {
    if helper_ok {
        Ok(SystemProxyState::Off)
    } else {
        Err(SystemProxyError::HelperFailed)
    }
}

pub fn overlay_enabled_after_toggle(
    requested: bool,
    helper_ok: bool,
) -> Result<bool, SystemProxyError> {
    if requested {
        enable(helper_ok).map(|_| true)
    } else {
        disable(helper_ok).map(|_| false)
    }
}
