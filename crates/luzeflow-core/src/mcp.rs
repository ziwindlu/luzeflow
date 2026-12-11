//! P12 MCP tool catalog. HTTP client runtime is deferred.

pub const OPENAPI_TOOLS: &[&str] = &[
    "getHealth",
    "getVersion",
    "getConfig",
    "putConfig",
    "getInspect",
    "putInspect",
    "getGateway",
    "putGateway",
];

pub fn put_inspect_tool_description() -> &'static str {
    "Update authorized HTTPS inspection. An empty allowedHosts list does not decrypt any host. 空列表不会解密任何主机。"
}

pub fn has_one_click_clear_allowlist_and_enable() -> bool {
    false
}

pub fn response_leaks_ca_private_key(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("begin private key")
        || lower.contains("ca/root.key")
        || lower.contains("root.key")
}
