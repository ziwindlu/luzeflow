use luzeflow_core::inspect::{tls_action, validate_enable, InspectError, TlsAction};

#[test]
fn disabled_or_empty_allowlist_passthrough() {
    assert_eq!(
        tls_action(false, "example.com", &["example.com".into()]),
        TlsAction::Passthrough
    );
    assert_eq!(tls_action(true, "example.com", &[]), TlsAction::Passthrough);
}

#[test]
fn allowlist_is_exact_and_case_insensitive() {
    let allowed = vec!["Example.COM".into()];
    assert_eq!(
        tls_action(true, "example.com", &allowed),
        TlsAction::Intercept
    );
    assert_eq!(
        tls_action(true, "other.com", &allowed),
        TlsAction::Passthrough
    );
}

#[test]
fn enable_without_trusted_ca_is_ca_not_trusted() {
    assert_eq!(
        validate_enable(true, false, &[]),
        Err(InspectError::CaNotTrusted)
    );
}

#[test]
fn wildcard_hosts_are_rejected() {
    assert_eq!(
        validate_enable(false, true, &["*.example.com".into()]),
        Err(InspectError::WildcardHost)
    );
}
