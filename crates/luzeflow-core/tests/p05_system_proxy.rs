use luzeflow_core::system_proxy::{
    disable, enable, overlay_enabled_after_toggle, proxy_target, SystemProxyError, SystemProxyState,
};

#[test]
fn inspect_off_targets_mixed_port() {
    assert_eq!(proxy_target(false, 7890, 9782), ("127.0.0.1", 7890));
}

#[test]
fn inspect_on_targets_inspect_port() {
    assert_eq!(proxy_target(true, 7890, 9782), ("127.0.0.1", 9782));
}

#[test]
fn helper_failure_keeps_overlay_off() {
    assert_eq!(enable(false), Err(SystemProxyError::HelperFailed));
    assert_eq!(disable(true), Ok(SystemProxyState::Off));
    assert_eq!(
        overlay_enabled_after_toggle(true, false),
        Err(SystemProxyError::HelperFailed)
    );
}
