use luzeflow_core::mcp::{
    has_one_click_clear_allowlist_and_enable, put_inspect_tool_description,
    response_leaks_ca_private_key, OPENAPI_TOOLS,
};

#[test]
fn tools_match_openapi_operations() {
    assert_eq!(
        OPENAPI_TOOLS,
        [
            "getHealth",
            "getVersion",
            "getConfig",
            "putConfig",
            "getInspect",
            "putInspect",
            "getGateway",
            "putGateway"
        ]
    );
}

#[test]
fn inspect_tool_describes_empty_allowlist_and_has_no_one_click_danger() {
    let description = put_inspect_tool_description();
    assert!(description.contains("空列表不会解密任何主机"));
    assert!(!has_one_click_clear_allowlist_and_enable());
    assert!(!response_leaks_ca_private_key(
        r#"{"enabled":true,"allowedHosts":[]}"#
    ));
    assert!(response_leaks_ca_private_key("-----BEGIN PRIVATE KEY-----"));
}
