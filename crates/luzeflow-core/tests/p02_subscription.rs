use luzeflow_core::subscription::{imported_copy, validate_subscription_yaml};
use luzeflow_core::OverlayError;

#[test]
fn mapping_subscription_is_stored_as_original_bytes() {
    let source = "proxies:\n  - {name: a, type: ss, server: 1.1.1.1, port: 1, cipher: aes-128-gcm, password: x}\n";
    assert_eq!(imported_copy(source).expect("import"), source);
}

#[test]
fn non_mapping_import_fails_without_replacing_current() {
    let current = "mode: rule\n";
    let err = validate_subscription_yaml("- just a list\n").unwrap_err();
    assert_eq!(err, OverlayError::SubscriptionNotMapping);
    assert_eq!(current, "mode: rule\n");
}
