use luzeflow_core::shutdown::{may_pretend_closed_after_failure, Residuals, ORDER};

#[test]
fn shutdown_order_matches_spec() {
    assert_eq!(
        ORDER,
        [
            "stop_gateway",
            "restore_system_proxy",
            "stop_tun",
            "stop_inspect",
            "stop_sidecar",
            "persist_overlay",
            "exit"
        ]
    );
    assert!(!may_pretend_closed_after_failure());
}

#[test]
fn residuals_require_recovery() {
    assert!(Residuals {
        system_proxy: true,
        pf: false,
        dhcp: false
    }
    .needs_recovery());
    assert!(!Residuals::default().needs_recovery());
}
