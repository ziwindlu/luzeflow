use luzeflow_core::privacy::{
    sidecar_filename_may_contain_mihomo, telemetry_allowed, user_visible_forbids_mihomo, LICENSE,
};

#[test]
fn no_telemetry_gpl_and_no_user_visible_mihomo() {
    assert!(!telemetry_allowed());
    assert_eq!(LICENSE, "GPL-3.0-only");
    assert!(user_visible_forbids_mihomo("Clash Meta 内核"));
    assert!(!user_visible_forbids_mihomo("mihomo kernel"));
    assert!(sidecar_filename_may_contain_mihomo(
        "mihomo-darwin-arm64-v1.19.30.gz"
    ));
}
