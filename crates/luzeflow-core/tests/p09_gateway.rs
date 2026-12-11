use luzeflow_core::gateway::{
    enable, forbids_bridge0, forbids_internet_sharing, forbids_wifi_ap,
    overlay_enabled_after_helper_failure, validate, GatewayError, DEFAULT_SUBNET,
};

#[test]
fn subnet_must_be_fixed_and_interface_required_when_enabled() {
    assert_eq!(
        validate(true, "", DEFAULT_SUBNET),
        Err(GatewayError::InterfaceRequired)
    );
    assert_eq!(
        validate(false, "", "10.0.0.0/24"),
        Err(GatewayError::SubnetUnsupported)
    );
    assert_eq!(validate(true, "en9", DEFAULT_SUBNET), Ok(()));
}

#[test]
fn helper_failure_does_not_leave_overlay_enabled() {
    assert_eq!(enable(false), Err(GatewayError::HelperFailed));
    assert!(!overlay_enabled_after_helper_failure());
    assert!(forbids_bridge0());
    assert!(forbids_internet_sharing());
    assert!(forbids_wifi_ap());
}
