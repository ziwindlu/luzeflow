//! P2 subscription import: mapping-only, never rewrite the source string.

use crate::overlay::{parse_mapping, OverlayError};

pub fn validate_subscription_yaml(source: &str) -> Result<(), OverlayError> {
    parse_mapping(source, OverlayError::SubscriptionNotMapping).map(|_| ())
}

/// Import stores the source as-is. The returned stored copy is the original bytes.
pub fn imported_copy(source: &str) -> Result<&str, OverlayError> {
    validate_subscription_yaml(source)?;
    Ok(source)
}
