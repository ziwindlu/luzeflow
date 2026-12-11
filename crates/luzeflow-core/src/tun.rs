//! P6 TUN overlay mapping. No utun / Network Extension.

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TunError {
    #[error("kernel_unavailable")]
    KernelUnavailable,
}

pub fn apply(want_enable: bool, sidecar_ok: bool) -> Result<bool, TunError> {
    if !sidecar_ok {
        return Err(TunError::KernelUnavailable);
    }
    Ok(want_enable)
}

pub fn overlay_enable_after_failure() -> bool {
    false
}
