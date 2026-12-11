//! P7 authorized HTTPS inspect policy. No TLS MITM runtime.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsAction {
    Passthrough,
    Intercept,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum InspectError {
    #[error("ca_not_trusted")]
    CaNotTrusted,
    #[error("wildcard hosts are not allowed")]
    WildcardHost,
}

pub fn host_allowed(host: &str, allowed_hosts: &[String]) -> bool {
    allowed_hosts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(host))
}

pub fn tls_action(enabled: bool, host: &str, allowed_hosts: &[String]) -> TlsAction {
    if !enabled {
        return TlsAction::Passthrough;
    }
    if !host_allowed(host, allowed_hosts) {
        return TlsAction::Passthrough;
    }
    TlsAction::Intercept
}

pub fn validate_allowed_hosts(hosts: &[String]) -> Result<(), InspectError> {
    if hosts.iter().any(|host| host.contains('*')) {
        Err(InspectError::WildcardHost)
    } else {
        Ok(())
    }
}

pub fn validate_enable(
    enabled: bool,
    ca_trusted: bool,
    allowed_hosts: &[String],
) -> Result<(), InspectError> {
    validate_allowed_hosts(allowed_hosts)?;
    if enabled && !ca_trusted {
        return Err(InspectError::CaNotTrusted);
    }
    Ok(())
}

pub fn inspect_then_mixed() -> bool {
    true
}
