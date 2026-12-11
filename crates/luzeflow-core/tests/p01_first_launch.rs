use luzeflow_core::first_launch::{kernel_version_label, EmptyState, KERNEL_COPY, PRODUCT_NAME};

#[test]
fn empty_state_is_not_a_kernel_error_page() {
    let state = EmptyState::without_subscription();
    assert_eq!(state.product_name, PRODUCT_NAME);
    assert_eq!(state.kernel_copy, KERNEL_COPY);
    assert!(!state.subscription_imported);
    assert!(!state.system_proxy);
    assert!(!state.tun);
    assert!(!state.inspect);
    assert!(!state.gateway);
    assert!(state.control_plane_required);
    assert!(!state.is_kernel_error_page());
}

#[test]
fn kernel_label_never_returns_bare_mihomo() {
    assert_eq!(kernel_version_label(None), "Clash Meta");
    assert_eq!(kernel_version_label(Some("1.19.30")), "Clash Meta 1.19.30");
    assert_eq!(
        kernel_version_label(Some("Clash Meta 1.19.30")),
        "Clash Meta 1.19.30"
    );
    assert!(!kernel_version_label(Some("1.19.30")).eq_ignore_ascii_case("mihomo"));
}
