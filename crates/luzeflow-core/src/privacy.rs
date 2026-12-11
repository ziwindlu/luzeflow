//! P14 privacy and license constraints.

pub const LICENSE: &str = "GPL-3.0-only";
pub const KERNEL_COPY: &str = "Clash Meta";
pub const INSPECT_COPY: &str = "授权 HTTPS 检视";

pub fn telemetry_allowed() -> bool {
    false
}

pub fn account_required() -> bool {
    false
}

pub fn user_visible_forbids_mihomo(text: &str) -> bool {
    !text.to_ascii_lowercase().contains("mihomo")
}

pub fn sidecar_filename_may_contain_mihomo(filename: &str) -> bool {
    filename.starts_with("mihomo-darwin-") && filename.ends_with(".gz")
}
