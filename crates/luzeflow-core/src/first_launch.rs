//! P1 first-launch empty state. No sidecar or network.

pub const PRODUCT_NAME: &str = "Luzeflow";
pub const KERNEL_COPY: &str = "Clash Meta";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyState {
    pub product_name: &'static str,
    pub kernel_copy: &'static str,
    pub subscription_imported: bool,
    pub system_proxy: bool,
    pub tun: bool,
    pub inspect: bool,
    pub gateway: bool,
    pub control_plane_required: bool,
}

impl EmptyState {
    pub fn without_subscription() -> Self {
        Self {
            product_name: PRODUCT_NAME,
            kernel_copy: KERNEL_COPY,
            subscription_imported: false,
            system_proxy: false,
            tun: false,
            inspect: false,
            gateway: false,
            control_plane_required: true,
        }
    }

    pub fn is_kernel_error_page(&self) -> bool {
        false
    }
}

pub fn kernel_version_label(sidecar_version: Option<&str>) -> String {
    match sidecar_version {
        Some(version) if version.starts_with("Clash Meta") => version.to_string(),
        Some(version) if !version.is_empty() => format!("Clash Meta {version}"),
        _ => KERNEL_COPY.to_string(),
    }
}
