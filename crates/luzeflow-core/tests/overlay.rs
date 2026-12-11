use luzeflow_core::{merge_overlay, strip_private_keys, DefaultPorts, OverlayError};

#[test]
fn subscription_yaml_is_not_rewritten() {
    let subscription = "mixed-port: 1111\nproxies:\n  - name: keep-me\n    type: http\n";
    let original = subscription.to_string();
    let runtime =
        merge_overlay(subscription, "mixed-port: 2222\n", DefaultPorts::default()).expect("merge");
    assert_eq!(subscription, original);
    assert!(
        runtime.yaml.contains("mixed-port: 2222"),
        "overlay port missing: {}",
        runtime.yaml
    );
    assert!(
        !runtime.yaml.contains("mixed-port: 1111"),
        "subscription port leaked into runtime: {}",
        runtime.yaml
    );
    assert!(
        runtime.yaml.contains("keep-me"),
        "subscription sequence should remain when overlay omits it: {}",
        runtime.yaml
    );
}

#[test]
fn overlay_fields_override_and_replace_sequences() {
    let subscription = "mode: rule\nproxies:\n  - name: sub\n";
    let overlay = "mode: direct\nproxies:\n  - name: overlay\n";
    let runtime = merge_overlay(subscription, overlay, DefaultPorts::default()).expect("merge");
    assert!(runtime.yaml.contains("mode: direct"));
    assert!(runtime.yaml.contains("name: overlay"));
    assert!(!runtime.yaml.contains("name: sub"));
    assert!(!runtime.yaml.contains("mode: rule"));
}

#[test]
fn default_ports_fill_runtime_config_only() {
    let subscription = "mode: rule\n";
    let runtime = merge_overlay(subscription, "", DefaultPorts::default()).expect("merge");
    assert_eq!(runtime.mixed_port, 7890);
    assert_eq!(runtime.kernel_api_port, 9090);
    assert_eq!(runtime.inspect_port, 9782);
    assert!(runtime.yaml.contains("mixed-port: 7890"));
    assert!(runtime.yaml.contains("127.0.0.1:9090"));
    assert!(runtime.yaml.contains("inspect-port: 9782"));
    assert_eq!(subscription, "mode: rule\n");
}

#[test]
fn overlay_ports_win_over_defaults() {
    let overlay = concat!(
        "mixed-port: 1080\n",
        "external-controller: 127.0.0.1:19090\n",
        "inspect-port: 19782\n",
    );
    let runtime = merge_overlay("mode: rule\n", overlay, DefaultPorts::default()).expect("merge");
    assert_eq!(runtime.mixed_port, 1080);
    assert_eq!(runtime.kernel_api_port, 19090);
    assert_eq!(runtime.inspect_port, 19782);
}

#[test]
fn rejects_non_mapping_subscription() {
    let err = merge_overlay("- just a list\n", "", DefaultPorts::default()).unwrap_err();
    assert_eq!(err, OverlayError::SubscriptionNotMapping);
}

#[test]
fn strip_private_keys_removes_luzeflow_keys_after_merge() {
    let subscription = concat!(
        "mode: rule\n",
        "tun:\n",
        "  enable: true\n",
        "log-level: info\n",
        "user-rules: ['MATCH,DIRECT']\n",
    );
    let original = subscription.to_string();
    let overlay = concat!(
        "inspect:\n",
        "  enable: true\n",
        "inspect-port: 19782\n",
        "system-proxy:\n",
        "  enable: true\n",
        "gateway:\n",
        "  enable: false\n",
        "selected-proxy: node-a\n",
        "user-rules: ['MATCH,REJECT']\n",
        "mixed-port: 1080\n",
        "external-controller: 127.0.0.1:19090\n",
    );
    let runtime = merge_overlay(subscription, overlay, DefaultPorts::default()).expect("merge");
    assert_eq!(subscription, original);
    assert!(
        runtime.yaml.contains("inspect-port: 19782"),
        "merge still emits inspect-port into runtime YAML: {}",
        runtime.yaml
    );

    let stripped = strip_private_keys(&runtime.yaml).expect("strip");
    assert_eq!(subscription, original);

    for key in [
        "inspect:",
        "inspect-port:",
        "system-proxy:",
        "gateway:",
        "selected-proxy:",
        "user-rules:",
    ] {
        assert!(
            !stripped.contains(key),
            "stripped Clash Meta YAML still has {key}: {stripped}"
        );
    }

    for key in [
        "mixed-port: 1080",
        "external-controller: 127.0.0.1:19090",
        "mode: rule",
        "tun:",
        "log-level: info",
    ] {
        assert!(
            stripped.contains(key),
            "stripped Clash Meta YAML missing {key}: {stripped}"
        );
    }
}

#[test]
fn strip_private_keys_keeps_unknown_top_level_clash_key() {
    let yaml = concat!(
        "mixed-port: 7890\n",
        "secret: keep-me\n",
        "inspect-port: 9782\n",
    );
    let stripped = strip_private_keys(yaml).expect("strip");
    assert!(
        stripped.contains("secret: keep-me"),
        "unknown Clash key dropped: {stripped}"
    );
    assert!(
        stripped.contains("mixed-port: 7890"),
        "kernel field dropped: {stripped}"
    );
    assert!(
        !stripped.contains("inspect-port:"),
        "inspect-port leaked into Clash Meta YAML: {stripped}"
    );
}

#[test]
fn strip_private_keys_rejects_non_mapping_runtime_yaml() {
    let err = strip_private_keys("- just a list\n").unwrap_err();
    assert_eq!(
        err,
        OverlayError::Parse("runtime YAML is not a mapping".into())
    );
}
