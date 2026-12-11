use luzeflow_core::helper::{is_allowed, is_forbidden};

#[test]
fn helper_allowlist_rejects_bridge_and_shell() {
    assert!(is_allowed("set_system_proxy"));
    assert!(is_allowed("enable_gateway"));
    assert!(is_forbidden("create_bridge0"));
    assert!(is_forbidden("execute_shell"));
    assert!(is_forbidden("internet_sharing"));
    assert!(is_forbidden("wifi_ap"));
}
