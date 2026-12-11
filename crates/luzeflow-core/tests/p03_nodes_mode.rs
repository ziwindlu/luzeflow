use luzeflow_core::merge_overlay;
use luzeflow_core::nodes::{proxy_names, ProxyMode};
use luzeflow_core::DefaultPorts;

#[test]
fn node_list_comes_from_subscription_proxies() {
    let subscription = concat!(
        "proxies:\n",
        "  - name: node-a\n",
        "    type: ss\n",
        "  - name: node-b\n",
        "    type: ss\n",
    );
    let names = proxy_names(subscription).expect("names");
    assert_eq!(names, vec!["node-a", "node-b"]);
}

#[test]
fn selected_proxy_and_mode_live_in_overlay_not_subscription() {
    let subscription = "proxies:\n  - {name: node-a, type: ss}\nmode: rule\n";
    let original = subscription.to_string();
    let overlay = "mode: global\nselected-proxy: node-a\n";
    let runtime = merge_overlay(subscription, overlay, DefaultPorts::default()).expect("merge");
    assert_eq!(subscription, original);
    assert!(runtime.yaml.contains("mode: global"));
    assert!(runtime.yaml.contains("selected-proxy: node-a"));
    assert_eq!(ProxyMode::parse("global"), Some(ProxyMode::Global));
}
