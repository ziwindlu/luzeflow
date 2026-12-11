use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    net::Ipv4Addr,
    path::Path,
    process::Command,
};

type RouteResult<T> = Result<T, String>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemRoute {
    family: &'static str,
    destination: String,
    gateway: String,
    flags: String,
    interface: String,
    expires: Option<String>,
    managed_cidr: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StaticRoute {
    network: Ipv4Addr,
    prefix: u8,
    gateway: Ipv4Addr,
}

impl StaticRoute {
    fn parse(destination: &str, gateway: &str) -> RouteResult<Self> {
        let (address, length) = destination.split_once('/').ok_or("请输入带前缀长度的 IPv4 CIDR")?;
        let prefix = length.parse::<u8>().map_err(|_| "前缀长度须为 1 到 32")?;
        if !(1..=32).contains(&prefix) || length != prefix.to_string() {
            return Err("前缀长度须为 1 到 32 的十进制整数".into());
        }
        let network = address
            .parse::<Ipv4Addr>()
            .map_err(|_| "目标须为点分十进制 IPv4 地址")?;
        let gateway = gateway
            .parse::<Ipv4Addr>()
            .map_err(|_| "网关须为点分十进制 IPv4 地址")?;
        let mask = u32::MAX << (32 - prefix);
        let base = Ipv4Addr::from(u32::from(network) & mask);
        if base != network {
            return Err(format!("目标含主机位，请明确输入网络地址 {base}/{prefix}"));
        }
        for address in [network, gateway] {
            if address.octets()[0] == 0
                || address.octets()[0] >= 224
                || address.is_loopback()
                || address.is_link_local()
            {
                return Err(format!("目标和网关均须为单播地址，已保护地址 {address}"));
            }
        }
        if prefix == 32 && gateway == network {
            return Err("主机路由的目标与网关须不同".into());
        }
        Ok(Self {
            network,
            prefix,
            gateway,
        })
    }

    fn cidr(self) -> String {
        format!("{}/{}", self.network, self.prefix)
    }

    // Darwin netstat abbreviates trailing zero octets and omits a classful mask.
    fn kernel_names(self) -> [String; 3] {
        let full = self.network.to_string();
        let octets = match self.network.octets()[0] {
            0..=127 => 1,
            128..=191 => 2,
            _ => 3,
        };
        let mut short = full.as_str();
        for _ in octets..4 {
            short = short.strip_suffix(".0").unwrap_or(short);
        }
        let network = if self.prefix == octets * 8 {
            short.to_owned()
        } else {
            format!("{short}/{}", self.prefix)
        };
        let cidr = self.cidr();
        let host = if self.prefix == 32 { full } else { cidr.clone() };
        [network, host, cidr]
    }

    fn matching_rows(self, rows: &[SystemRoute]) -> impl Iterator<Item = usize> + '_ {
        let names = self.kernel_names();
        rows.iter()
            .enumerate()
            .filter_map(move |(index, row)| (row.family == "IPv4" && names.contains(&row.destination)).then_some(index))
    }

    fn owned_row(self, rows: &[SystemRoute]) -> Option<usize> {
        let mut matches = self.matching_rows(rows);
        let index = matches.next()?;
        let row = &rows[index];
        let flags = &row.flags;
        (matches.next().is_none()
            && row.gateway == self.gateway.to_string()
            && "UGS1".chars().all(|flag| flags.contains(flag))
            && flags.chars().all(|flag| "UGHS1ci".contains(flag))
            && flags.contains('H') == (self.prefix == 32)
            && row.expires.is_none())
        .then_some(index)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    Delete,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    route: StaticRoute,
    interface: Option<String>,
}

impl Receipt {
    fn live_row(&self, rows: &[SystemRoute]) -> Option<usize> {
        self.route
            .owned_row(rows)
            .filter(|&i| self.interface.as_ref().is_none_or(|dev| *dev == rows[i].interface))
    }
}

fn parse_table(text: &str, family: &'static str, section: &str) -> RouteResult<Vec<SystemRoute>> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let invalid = || format!("无法识别 macOS {family} 路由表，请刷新重试");
    if lines.next() != Some("Routing tables") {
        return Err(invalid());
    }
    let Some(heading) = lines.next() else {
        return Ok(Vec::new());
    };
    if heading != section
        || !lines.next().is_some_and(|line| {
            line.split_whitespace()
                .eq(["Destination", "Gateway", "Flags", "Netif", "Expire"])
        })
    {
        return Err(invalid());
    }
    lines
        .map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            let [destination, gateway, flags, interface, rest @ ..] = fields.as_slice() else {
                return Err(invalid());
            };
            if rest.len() > 1 {
                return Err(invalid());
            }
            Ok(SystemRoute {
                family,
                destination: (*destination).into(),
                gateway: (*gateway).into(),
                flags: (*flags).into(),
                interface: (*interface).into(),
                expires: rest.first().map(|field| (*field).to_owned()),
                managed_cidr: None,
            })
        })
        .collect()
}

fn output(command: &mut Command, operation: &str) -> RouteResult<String> {
    let result = command
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("{operation}：{e}"))?;
    let error = String::from_utf8_lossy(&result.stderr);
    if !result.status.success() || !error.trim().is_empty() {
        if error.contains("(-128)") || error.contains("(-60006)") {
            return Err("管理员授权已取消".into());
        }
        return Err(format!("{operation}（{}）：{}", result.status, error.trim()));
    }
    String::from_utf8(result.stdout).map_err(|e| format!("{operation}：{e}"))
}

// Only this fixed program runs elevated. Recheck the exact row *after* the password dialog.
const GUARDED_ROUTE: &str = r#"set -eu
export LC_ALL=C
table=$(/usr/sbin/netstat -rnaW -f inet)
if ! printf '%s\n' "$table" | /usr/bin/awk -v op="$1" -v names="$5" -v gw="$4" -v dev="$6" -v flags="$7" '
    BEGIN { split(names, a, " "); for (i in a) targets["dst:" a[i]] = 1 }
    $1 == "Destination" && $2 == "Gateway" && $3 == "Flags" && $4 == "Netif" { header = 1; next }
    ("dst:" $1) in targets { count++; if (NF == 4 && $2 == gw && $3 == flags && $4 == dev) same++ }
    END { exit !(header && ((op == "add" && !count) || (op == "delete" && count == 1 && same == 1))) }
'; then
    echo '授权期间路由表已变化，请刷新后重新确认' >&2; exit 1
fi
reply=$(/sbin/route -n "$1" -inet "$2" "$3" "$4" -static -proto1 2>&1) || { echo "$reply" >&2; exit 1; }
case "$reply" in
    *": gateway $4") ;;
    *) echo "$reply" >&2; exit 1 ;;
esac"#;

const AUTHORIZE: &str = r#"on run argv
    set cmd to "/bin/sh -c " & quoted form of (item 1 of argv) & " luzeflow-route"
    repeat with arg in rest of argv
        set cmd to cmd & " " & quoted form of (contents of arg)
    end repeat
    set operation to "新增"
    if (item 2 of argv) is "delete" then set operation to "删除"
    set reason to "Luzeflow 请求" & operation & " IPv4 静态路由 " & (item 4 of argv) & "，网关 " & (item 5 of argv)
    do shell script cmd with prompt reason with administrator privileges
end run"#;

trait RouteSystem {
    fn list(&self) -> RouteResult<Vec<SystemRoute>>;
    fn change(&self, action: Action, target: StaticRoute, expected: Option<&SystemRoute>) -> RouteResult<()>;
}

struct MacRoutes;

impl RouteSystem for MacRoutes {
    fn list(&self) -> RouteResult<Vec<SystemRoute>> {
        let mut rows = Vec::new();
        for (af, family, section) in [("inet", "IPv4", "Internet:"), ("inet6", "IPv6", "Internet6:")] {
            let text = output(
                Command::new("/usr/sbin/netstat").args(["-rnaW", "-f", af]),
                "读取内核路由失败",
            )?;
            rows.extend(parse_table(&text, family, section)?);
        }
        Ok(rows)
    }

    fn change(&self, action: Action, target: StaticRoute, expected: Option<&SystemRoute>) -> RouteResult<()> {
        output(&mut authorized_command(action, target, expected), "管理员路由操作失败")?;
        Ok(())
    }
}

fn authorized_command(action: Action, target: StaticRoute, expected: Option<&SystemRoute>) -> Command {
    let (kind, destination) = if target.prefix == 32 {
        ("-host", target.network.to_string())
    } else {
        ("-net", target.cidr())
    };
    let verb = if action == Action::Add { "add" } else { "delete" };
    let mut command = Command::new("/usr/bin/osascript");
    command.args([
        "-e",
        AUTHORIZE,
        "--",
        GUARDED_ROUTE,
        verb,
        kind,
        &destination,
        &target.gateway.to_string(),
        &target.kernel_names().join(" "),
        expected.map_or("", |row| &row.interface),
        expected.map_or("", |row| &row.flags),
    ]);
    command
}

fn receipt_error(error: impl std::fmt::Display) -> String {
    format!("无法访问本机静态路由管理记录：{error}")
}

fn receipts(dir: &Path) -> RouteResult<Vec<Receipt>> {
    match fs::read(dir.join("managed.json")) {
        Ok(data) => serde_json::from_slice(&data).map_err(receipt_error),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(receipt_error(e)),
    }
}

fn stage_receipts(dir: &Path, entries: &[Receipt]) -> RouteResult<()> {
    fs::write(
        dir.join("managed.tmp"),
        serde_json::to_vec(entries).map_err(receipt_error)?,
    )
    .map_err(receipt_error)
}

fn publish_receipts(dir: &Path) -> RouteResult<()> {
    fs::rename(dir.join("managed.tmp"), dir.join("managed.json")).map_err(receipt_error)
}

fn mark_managed(mut rows: Vec<SystemRoute>, entries: &[Receipt]) -> Vec<SystemRoute> {
    for entry in entries {
        if let Some(index) = entry.live_row(&rows) {
            rows[index].managed_cidr = Some(entry.route.cidr());
        }
    }
    rows
}

fn mutate(system: &impl RouteSystem, dir: &Path, action: Action, target: StaticRoute) -> RouteResult<Vec<SystemRoute>> {
    fs::create_dir_all(dir).map_err(receipt_error)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("writer.lock"))
        .map_err(receipt_error)?;
    lock.lock().map_err(receipt_error)?;
    let mut entries = receipts(dir)?;
    let before = system.list()?;
    let expected = match action {
        Action::Add => {
            if target.matching_rows(&before).next().is_some() {
                return Err("该目标已有内核路由，请选择其他目标".into());
            }
            entries.retain(|entry| entry.route != target);
            entries.push(Receipt {
                route: target,
                interface: None,
            });
            // Reserve storage before authorization. Listing ignores uncommitted receipts.
            stage_receipts(dir, &entries)?;
            None
        }
        Action::Delete => {
            let index = entries
                .iter()
                .find(|entry| entry.route == target)
                .and_then(|entry| entry.live_row(&before))
                .ok_or("只能删除本页添加且与当前内核记录一致的静态路由")?;
            Some(&before[index])
        }
    };
    let changed = system.change(action, target, expected).and_then(|()| {
        if action == Action::Add {
            // A subsequent failed read must not orphan a successfully installed route.
            publish_receipts(dir).map_err(|e| format!("内核已执行新增，保存管理记录失败：{e}"))?;
        }
        Ok(())
    });
    let readback = system.list().map_err(|e| format!("操作后读取内核路由表失败：{e}"));
    if let Err(error) = changed {
        let mut detail = error;
        if let Err(e) = readback {
            detail.push_str(&format!("。{e}"));
        }
        return Err(detail);
    }
    let rows = readback?;
    match action {
        Action::Add => {
            let index = target
                .owned_row(&rows)
                .ok_or("操作已执行，内核回读未确认新增路由，请刷新核对")?;
            if let Some(entry) = entries.iter_mut().find(|entry| entry.route == target) {
                entry.interface = Some(rows[index].interface.clone());
            }
        }
        Action::Delete => {
            if target.matching_rows(&rows).next().is_some() {
                return Err("操作已执行，内核回读仍有该目标路由，请刷新核对".into());
            }
            entries.retain(|entry| entry.route != target);
        }
    }
    stage_receipts(dir, &entries)?;
    publish_receipts(dir)?;
    Ok(mark_managed(rows, &entries))
}

async fn run(change: Option<(Action, StaticRoute)>) -> RouteResult<Vec<SystemRoute>> {
    if !cfg!(target_os = "macos") {
        return Err("系统路由表管理需要 macOS".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let dir = crate::utils::dirs::app_home_dir()
            .map_err(receipt_error)?
            .join("luzeflow-routes");
        match change {
            Some((action, target)) => mutate(&MacRoutes, &dir, action, target),
            None => Ok(mark_managed(MacRoutes.list()?, &receipts(&dir)?)),
        }
    })
    .await
    .map_err(|e| format!("路由任务中断：{e}"))?
}

#[tauri::command]
pub async fn luzeflow_list_routes() -> RouteResult<Vec<SystemRoute>> {
    run(None).await
}

#[tauri::command]
pub async fn luzeflow_add_ipv4_route(destination: String, gateway: String) -> RouteResult<Vec<SystemRoute>> {
    run(Some((Action::Add, StaticRoute::parse(&destination, &gateway)?))).await
}

#[tauri::command]
pub async fn luzeflow_delete_ipv4_route(destination: String, gateway: String) -> RouteResult<Vec<SystemRoute>> {
    run(Some((Action::Delete, StaticRoute::parse(&destination, &gateway)?))).await
}

#[cfg(test)]
#[path = "luzeflow_routes_tests.rs"]
mod tests;
