use luzeflow_core::tun::{apply, overlay_enable_after_failure, TunError};

#[test]
fn sidecar_failure_does_not_pretend_tun_is_on() {
    assert_eq!(apply(true, false), Err(TunError::KernelUnavailable));
    assert!(!overlay_enable_after_failure());
}

#[test]
fn sidecar_ok_maps_overlay_boolean() {
    assert_eq!(apply(true, true), Ok(true));
    assert_eq!(apply(false, true), Ok(false));
}
