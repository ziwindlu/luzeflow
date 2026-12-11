use super::{Action, Receipt, RouteResult, RouteSystem, StaticRoute, SystemRoute};
use super::{mark_managed, mutate, parse_table, publish_receipts, receipts, stage_receipts};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    error::Error,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

type TestResult = Result<(), Box<dyn Error>>;
const HEADER: &str = "Routing tables\n\nInternet:\nDestination  Gateway  Flags  Netif  Expire\n";
const SYSTEM: &str = "default 192.0.2.1 UGScg en0\n";
const ADDED: &str = "10.20/16 192.0.2.1 UGS1c en0\n";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "luzeflow-route-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn target() -> RouteResult<StaticRoute> {
    StaticRoute::parse("10.20.0.0/16", "192.0.2.1")
}

fn table(rows: &str) -> RouteResult<Vec<SystemRoute>> {
    parse_table(&format!("{HEADER}{rows}"), "IPv4", "Internet:")
}

struct Stub<'a> {
    reads: RefCell<VecDeque<Result<&'a str, &'a str>>>,
    calls: Cell<usize>,
    failure: Option<&'a str>,
}

impl<'a> Stub<'a> {
    fn new(reads: &[Result<&'a str, &'a str>]) -> Self {
        Self {
            reads: RefCell::new(reads.iter().copied().collect()),
            calls: Cell::new(0),
            failure: None,
        }
    }
}

impl RouteSystem for Stub<'_> {
    fn list(&self) -> RouteResult<Vec<SystemRoute>> {
        table(self.reads.borrow_mut().pop_front().ok_or("unexpected read")??)
    }

    fn change(&self, action: Action, spec: StaticRoute, row: Option<&SystemRoute>) -> RouteResult<()> {
        assert_eq!(spec, target()?);
        assert_eq!(action == Action::Delete, row.is_some());
        self.calls.set(self.calls.get() + 1);
        self.failure.map_or(Ok(()), |e| Err(e.to_owned()))
    }
}

#[test]
fn reads_darwin_columns_and_preserves_ipv6_scopes() -> TestResult {
    let rows = table("default link#9 UCSIg utun4 !\n192.0.2.10 aa:bb:cc:dd:ee:ff UHLWI en0 543\n")?;
    assert_eq!(rows[0].interface, "utun4");
    assert_eq!(rows[1].expires.as_deref(), Some("543"));
    let text =
        "Routing tables\nInternet6:\nDestination Gateway Flags Netif Expire\nfe80::%en0/64 fe80::1%en0 UcI en0\n";
    let rows = parse_table(text, "IPv6", "Internet6:")?;
    assert_eq!(
        (&*rows[0].destination, &*rows[0].gateway),
        ("fe80::%en0/64", "fe80::1%en0")
    );
    assert_eq!(rows[0].family, "IPv6");
    assert!(rows[0].managed_cidr.is_none());
    assert!(parse_table("Routing tables\n", "IPv4", "Internet:")?.is_empty());
    for broken in [
        "",
        "netstat failed",
        "Routing tables\nInternet:\n???",
        &format!("{HEADER}10 127.0.0.1\n"),
    ] {
        assert!(parse_table(broken, "IPv4", "Internet:").is_err());
    }
    Ok(())
}

#[test]
fn requires_explicit_unicast_cidr_and_numeric_gateway() -> TestResult {
    for destination in [
        "",
        "default",
        "0.0.0.0/0",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "224.0.0.0/4",
        "255.255.255.255/32",
        "10.20.1.0/16",
        "10.20/16",
        "10.20.0.0",
        "10.20.0.0/+16",
        "10.20.0.0/016",
        "10.20.0.0/33",
        "10.20.0.0/16; id",
        "-net",
        "::/64",
    ] {
        assert!(StaticRoute::parse(destination, "192.0.2.1").is_err(), "{destination}");
    }
    for gateway in [
        "",
        "gw.local",
        "0.0.0.0",
        "240.0.0.1",
        "127.0.0.1",
        "::1",
        "1.1.1.1\nid",
    ] {
        assert!(StaticRoute::parse("10.20.0.0/16", gateway).is_err(), "{gateway}");
    }
    assert!(StaticRoute::parse("192.0.2.1/32", "192.0.2.1").is_err());
    for (network, label) in [
        ("10.0.0.0/8", "10"),
        ("10.20.0.0/16", "10.20/16"),
        ("128.0.0.0/2", "128.0/2"),
        ("172.16.0.0/16", "172.16"),
        ("192.0.2.0/24", "192.0.2"),
        ("192.0.2.0/32", "192.0.2.0"),
        ("192.0.2.2/31", "192.0.2.2/31"),
    ] {
        assert!(
            StaticRoute::parse(network, "192.0.2.1")?
                .kernel_names()
                .contains(&label.to_owned()),
            "{network}"
        );
    }
    Ok(())
}

#[test]
fn round_trip_uses_readback_and_persists_ownership_across_commands() -> TestResult {
    let dir = Scratch::new()?;
    let both = format!("{SYSTEM}{ADDED}");
    let mac = Stub::new(&[Ok(SYSTEM), Ok(&both), Ok(&both), Ok(SYSTEM)]);
    let added = mutate(&mac, &dir.0, Action::Add, target()?)?;
    assert!(added[0].managed_cidr.is_none());
    assert_eq!(added[1].managed_cidr.as_deref(), Some("10.20.0.0/16"));
    let refreshed = mark_managed(table(&both)?, &receipts(&dir.0)?);
    assert_eq!(refreshed[1].managed_cidr, added[1].managed_cidr);
    assert_eq!(mutate(&mac, &dir.0, Action::Delete, target()?)?.len(), 1);
    assert!(receipts(&dir.0)?.is_empty());
    assert_eq!(mac.calls.get(), 2);
    assert!(mac.reads.borrow().is_empty());
    Ok(())
}

#[test]
fn refuses_existing_foreign_replaced_and_ambiguous_routes_before_authorization() -> TestResult {
    let dir = Scratch::new()?;
    for action in [Action::Add, Action::Delete] {
        let mac = Stub::new(&[Ok(ADDED)]);
        assert!(mutate(&mac, &dir.0, action, target()?).is_err());
        assert_eq!(mac.calls.get(), 0);
    }
    let entries = [Receipt {
        route: target()?,
        interface: Some("en0".into()),
    }];
    stage_receipts(&dir.0, &entries)?;
    publish_receipts(&dir.0)?;
    for row in [
        "default 192.0.2.1 UGS1 en0",
        "10.20/16 192.0.2.1 UGSc en0",
        "10.20/16 192.0.2.2 UGS1c en0",
        "10.20/16 192.0.2.1 UGS1c en1",
        "10.20/16 192.0.2.1 UGS1cI en0",
        "10.20/16 link#4 UCS1 en0",
        "10.20/16 192.0.2.1 UGS1cW en0",
        "10.20/16 192.0.2.1 UGS1c en0 10",
        "10.20/16 192.0.2.1 UGS1c en0\n10.20/16 192.0.2.5 UGS1cI en1",
    ] {
        let mac = Stub::new(&[Ok(row)]);
        assert!(
            mark_managed(table(row)?, &entries)
                .iter()
                .all(|r| r.managed_cidr.is_none())
        );
        assert!(mutate(&mac, &dir.0, Action::Delete, target()?).is_err(), "{row}");
        assert_eq!(mac.calls.get(), 0);
    }
    Ok(())
}

#[test]
fn failed_authorization_is_read_back_and_does_not_adopt_foreign_routes() -> TestResult {
    let dir = Scratch::new()?;
    let mac = Stub {
        failure: Some("管理员授权已取消"),
        ..Stub::new(&[Ok(SYSTEM), Ok(ADDED)])
    };
    assert!(mutate(&mac, &dir.0, Action::Add, target()?).is_err_and(|e| e.contains("已取消")));
    assert!(mac.reads.borrow().is_empty());
    assert!(receipts(&dir.0)?.is_empty());
    Ok(())
}

#[test]
fn distinguishes_failed_reads_from_failed_mutations_and_allows_recovery() -> TestResult {
    let dir = Scratch::new()?;
    let mac = Stub::new(&[Err("netstat unavailable")]);
    assert!(mutate(&mac, &dir.0, Action::Add, target()?).is_err());
    assert_eq!(mac.calls.get(), 0);
    let mac = Stub::new(&[Ok(SYSTEM), Err("netstat unavailable")]);
    assert!(
        mutate(&mac, &dir.0, Action::Add, target()?).is_err_and(|e| e.contains("回读") || e.contains("操作后读取"))
    );
    let mac = Stub::new(&[Ok(ADDED), Ok(ADDED)]);
    assert!(mutate(&mac, &dir.0, Action::Delete, target()?).is_err_and(|e| e.contains("仍有")));
    assert_eq!(receipts(&dir.0)?.len(), 1);
    let mac = Stub::new(&[Ok(ADDED), Ok(SYSTEM)]);
    mutate(&mac, &dir.0, Action::Delete, target()?)?;
    let mac = Stub::new(&[Ok(SYSTEM), Ok(SYSTEM)]);
    assert!(mutate(&mac, &dir.0, Action::Add, target()?).is_err_and(|e| e.contains("未确认")));
    Ok(())
}

#[test]
fn corrupt_receipts_stop_the_write() -> TestResult {
    let dir = Scratch::new()?;
    fs::write(dir.0.join("managed.json"), "broken")?;
    let mac = Stub::new(&[]);
    assert!(mutate(&mac, &dir.0, Action::Add, target()?).is_err_and(|e| e.contains("管理记录")));
    assert_eq!(mac.calls.get(), 0);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn authorized_shell_rechecks_the_table_and_recognizes_bsd_route_errors() -> TestResult {
    use super::{AUTHORIZE, GUARDED_ROUTE, authorized_command};
    use std::process::Command;

    let dir = Scratch::new()?;
    let fixture = dir.0.join("table");
    let calls = dir.0.join("calls");
    // Only the table and route binaries are substituted. Exercise the actual guard and argv.
    let shell = GUARDED_ROUTE
        .replace("/usr/sbin/netstat -rnaW -f inet", "/bin/cat \"$TABLE\"")
        .replace("/sbin/route -n", "fake_route -n");
    let shell = format!("fake_route() {{ printf '%s\\n' \"$@\" > \"$CALLS\"; echo \"$REPLY\"; }}\n{shell}");
    for (action, spec, live, expected, reply, invoked, success) in [
        (
            Action::Add,
            target()?,
            SYSTEM,
            None,
            "add net 10.20.0.0: gateway 192.0.2.1",
            true,
            true,
        ),
        (Action::Add, target()?, ADDED, None, "", false, false),
        (
            Action::Delete,
            target()?,
            ADDED,
            Some(ADDED),
            "delete net 10.20.0.0: gateway 192.0.2.1",
            true,
            true,
        ),
        (
            Action::Delete,
            target()?,
            "10.20/16 192.0.2.1 UGSc en0",
            Some(ADDED),
            "",
            false,
            false,
        ),
        (
            Action::Delete,
            target()?,
            "10.20/16 192.0.2.1 UGS1c en1",
            Some(ADDED),
            "",
            false,
            false,
        ),
        (
            Action::Add,
            target()?,
            SYSTEM,
            None,
            "add net 10.20.0.0: gateway 192.0.2.1: File exists",
            true,
            false,
        ),
        (
            Action::Add,
            StaticRoute::parse("192.0.2.10/32", "192.0.2.1")?,
            SYSTEM,
            None,
            "add host 192.0.2.10: gateway 192.0.2.1",
            true,
            true,
        ),
    ] {
        fs::write(&fixture, format!("{HEADER}{live}"))?;
        if calls.exists() {
            fs::remove_file(&calls)?;
        }
        let row = expected.map(table).transpose()?.unwrap_or_default();
        let command = authorized_command(action, spec, row.first());
        assert_eq!(command.get_program(), "/usr/bin/osascript");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args[..4], ["-e", AUTHORIZE, "--", GUARDED_ROUTE]);
        let out = Command::new("/bin/sh")
            .args(["-c", &shell, "luzeflow-route"])
            .args(&args[4..])
            .env("TABLE", &fixture)
            .env("CALLS", &calls)
            .env("REPLY", reply)
            .output()?;
        assert_eq!(
            out.status.success(),
            success,
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(calls.exists(), invoked);
        if invoked {
            let kind = if spec.prefix == 32 { "-host" } else { "-net" };
            let address = if spec.prefix == 32 {
                spec.network.to_string()
            } else {
                spec.cidr()
            };
            let verb = if action == Action::Add { "add" } else { "delete" };
            assert_eq!(
                fs::read_to_string(&calls)?,
                format!("-n\n{verb}\n-inet\n{kind}\n{address}\n192.0.2.1\n-static\n-proto1\n")
            );
        }
    }
    Ok(())
}
