use std::{fs, os::unix::fs::PermissionsExt};

use super::*;

#[test]
fn requires_matching_nonroot_user_ids_and_an_unprivileged_executable() {
    for (uid, euid) in [(0, 0), (501, 0), (0, 501), (501, 502)] {
        assert!(matches!(
            require_unprivileged_cli(uid, euid, 0o755),
            Err(CliError::Privileged)
        ));
    }
    for mode in [0o4755, 0o2755, 0o6755] {
        assert!(matches!(
            require_unprivileged_cli(501, 501, mode),
            Err(CliError::Privileged)
        ));
    }
    assert!(require_unprivileged_cli(501, 501, 0o755).is_ok());
}

#[tokio::test]
async fn reads_status_under_the_callers_identity_with_fixed_arguments() {
    let directory = tempfile::tempdir().unwrap();
    let cli = directory.path().join("tailscale");
    let uid = unsafe { libc::getuid() };
    let script = format!(
        r#"#!/bin/sh
[ "$#" = 2 ] && [ "$1" = status ] && [ "$2" = --json ] || exit 1
[ "$TAILSCALE_BE_CLI" = 1 ] && [ "$(/usr/bin/id -u)" = "{uid}" ] || exit 1
exec /bin/cat "$0.json"
"#
    );
    fs::write(&cli, script).unwrap();
    fs::write(
        cli.with_extension("json"),
        br#"{
        "BackendState": "Running", "TailscaleIPs": ["100.64.0.1"],
        "ExitNodeStatus": {"Online": true, "TailscaleIPs": ["100.64.0.2/32"]}
    }"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    let result = read_status(&cli).await;
    if uid == 0 || uid != unsafe { libc::geteuid() } {
        assert!(matches!(result, Err(CliError::Privileged)));
    } else {
        assert_eq!(
            result.unwrap().gateway_exit(),
            Ok((Ipv4Addr::new(100, 64, 0, 1), "100.64.0.2".parse().unwrap()))
        );
    }
}

#[tokio::test]
async fn enforces_the_cli_timeout() {
    let result = timeout(
        CLI_TIMEOUT + Duration::from_secs(5),
        run_cli(Path::new("/bin/sleep"), &["60"]),
    )
    .await
    .unwrap();
    if unsafe { libc::getuid() == 0 || libc::getuid() != libc::geteuid() } {
        assert!(matches!(result, Err(CliError::Privileged)));
    } else {
        assert!(matches!(result, Err(CliError::TimedOut)));
    }
}
