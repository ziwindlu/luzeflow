use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::super::{numbered_interface, Egress, Interface, Settings};

pub(super) const IFCONFIG: &str = "/sbin/ifconfig";
pub(super) const PFCTL: &str = "/sbin/pfctl";
pub(super) const SYSCTL: &str = "/usr/sbin/sysctl";
pub(super) const ANCHOR: &str = "com.apple/000.luzeflow.gateway";

#[derive(Clone, Default)]
pub(super) struct Link {
    up: bool,
    member_of_bridge: bool,
    mac: Option<String>,
    addresses: Vec<(Ipv4Addr, u32)>,
    vlan: Option<(u16, String)>,
}

impl Link {
    pub fn up(&self) -> bool {
        self.up
    }

    pub fn mac(&self) -> Option<&str> {
        self.mac.as_deref()
    }

    pub fn has_address(&self, ip: Ipv4Addr) -> bool {
        self.addresses.iter().any(|(address, _)| *address == ip)
    }

    pub fn has_gateway(&self, gateway: Ipv4Addr) -> bool {
        self.addresses.contains(&(gateway, 0xffff_ff00))
    }

    pub fn unnumbered(&self) -> bool {
        self.addresses.is_empty()
    }

    pub fn is_vlan(&self, parent: &str, tag: u16) -> bool {
        self.vlan
            .as_ref()
            .is_some_and(|(value, name)| *value == tag && name == parent)
    }

    pub fn unconfigured_vlan(&self) -> bool {
        self.vlan.as_ref().map_or(true, |(value, _)| *value == 0)
    }
}

pub(super) struct Inventory {
    pub links: BTreeMap<String, Link>,
    pub interfaces: Vec<Interface>,
}

impl Inventory {
    pub async fn read() -> Result<Self, String> {
        let (interfaces, ports) = tokio::try_join!(
            run(IFCONFIG, &["-a"], None),
            run("/usr/sbin/networksetup", &["-listallhardwareports"], None),
        )?;
        Ok(Self::parse(&interfaces, &ports))
    }

    fn parse(interfaces: &str, ports: &str) -> Self {
        let links = parse_links(interfaces);
        let ethernet = ethernet_ports(ports);
        let thunderbolt = ports
            .lines()
            .zip(ports.lines().skip(1))
            .any(|(label, device)| {
                label.trim() == "Hardware Port: Thunderbolt Bridge"
                    && device.trim() == "Device: bridge0"
            });
        let interfaces = links
            .iter()
            .filter_map(|(name, link)| {
                if link.member_of_bridge || link.mac().is_none() {
                    return None;
                }
                if name == "bridge0" && thunderbolt {
                    return Some(Interface {
                        name: name.clone(),
                        label: "Thunderbolt Bridge".into(),
                        dedicated: false,
                        supports_vlan: false,
                    });
                }
                let label = ethernet.get(name).cloned().or_else(|| {
                    link.vlan
                        .as_ref()
                        .filter(|(_, parent)| ethernet.contains_key(parent))
                        .map(|(tag, parent)| format!("VLAN {tag} · {parent}"))
                })?;
                Some(Interface {
                    name: name.clone(),
                    label,
                    dedicated: link.addresses.iter().all(|(ip, _)| ip.is_link_local()),
                    supports_vlan: ethernet.contains_key(name),
                })
            })
            .collect();
        Self { links, interfaces }
    }

    pub fn preflight(&self, settings: &Settings) -> Result<(), String> {
        let candidate = self
            .interfaces
            .iter()
            .find(|candidate| candidate.name == settings.interface_name);
        let available = match settings.vlan_id {
            Some(_) => candidate.is_some_and(|candidate| candidate.supports_vlan),
            None => candidate.is_some_and(|candidate| {
                candidate.dedicated || (settings.lan.is_some() && candidate.name == "bridge0")
            }),
        };
        if !available {
            return Err(
                "所选网卡不可作为入口。请选择未配置 IPv4 的独立以太网网卡，或选择以太网创建 VLAN。"
                    .into(),
            );
        }
        let gateway = settings.address(1);
        if self.links.iter().any(|(name, link)| {
            link.addresses.iter().any(|(address, netmask)| {
                if name == "bridge0"
                    && settings.interface_name == *name
                    && *address == gateway
                    && *netmask == u32::MAX << 8
                {
                    return false;
                }
                let shared_mask = netmask & 0xffff_ff00;
                u32::from(*address) & shared_mask == u32::from(gateway) & shared_mask
            })
        }) {
            return Err(format!(
                "这台 Mac 已有与 {} 重叠的 IPv4 网络。",
                settings.subnet
            ));
        }
        if let Some(tag) = settings.vlan_id {
            if self
                .links
                .values()
                .any(|link| link.is_vlan(&settings.interface_name, tag))
            {
                return Err("所选以太网上已有这个 VLAN。可以选择该现有网卡。".into());
            }
        }
        Ok(())
    }

    pub fn free_vlan(&self) -> Result<String, String> {
        (90..=999)
            .map(|unit| format!("vlan{unit}"))
            .find(|name| !self.links.contains_key(name))
            .ok_or_else(|| "无法分配虚拟网卡名称。".into())
    }
}

pub(super) fn parse_links(text: &str) -> BTreeMap<String, Link> {
    let mut links = BTreeMap::<String, Link>::new();
    let mut members = Vec::new();
    let mut current = None::<String>;
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if !line.starts_with(char::is_whitespace) {
            let Some(name) = fields.next().and_then(|field| field.strip_suffix(':')) else {
                continue;
            };
            let flags = fields
                .next()
                .and_then(|field| field.split_once('<'))
                .and_then(|(_, tail)| tail.strip_suffix('>'))
                .unwrap_or_default();
            let link = links.entry(name.into()).or_default();
            link.up = flags.split(',').any(|flag| flag == "UP");
            current = Some(name.into());
            continue;
        }
        let Some(link) = current.as_ref().and_then(|name| links.get_mut(name)) else {
            continue;
        };
        match fields.next() {
            Some("inet") => {
                if let Some(ip) = fields.next() {
                    let Some(mask) = fields.skip_while(|field| *field != "netmask").nth(1) else {
                        continue;
                    };
                    if let (Ok(address), Ok(netmask)) = (
                        ip.parse(),
                        u32::from_str_radix(mask.trim_start_matches("0x"), 16),
                    ) {
                        link.addresses.push((address, netmask));
                    }
                }
            }
            Some("ether") => link.mac = fields.next().map(str::to_owned),
            Some("member:") => members.extend(fields.next().map(str::to_owned)),
            Some("vlan:") => {
                if let (Some(tag), Some("parent"), Some("interface:"), Some(parent)) =
                    (fields.next(), fields.next(), fields.next(), fields.next())
                {
                    link.vlan = tag.parse::<u16>().ok().map(|value| (value, parent.into()));
                }
            }
            _ => {}
        }
    }
    for member in members {
        if let Some(link) = links.get_mut(&member) {
            link.member_of_bridge = true;
        }
    }
    links
}

fn ethernet_ports(text: &str) -> BTreeMap<String, String> {
    let mut ports = BTreeMap::new();
    let mut label = None;
    for line in text.lines() {
        if let Some(port) = line.strip_prefix("Hardware Port: ") {
            let lower = port.to_ascii_lowercase();
            label = (lower.contains("ethernet") || lower.ends_with(" lan")).then_some(port);
        }
        if let Some(device) = line.strip_prefix("Device: ") {
            if let Some(port) = label.take().filter(|_| numbered_interface(device, "en")) {
                ports.insert(device.into(), port.into());
            }
        }
    }
    ports
}

pub(super) async fn get_links() -> Result<BTreeMap<String, Link>, String> {
    Ok(parse_links(&run(IFCONFIG, &["-a"], None).await?))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Route {
    pub interface: String,
    pub gateway: Option<Ipv4Addr>,
    prefix: u32,
}

pub(super) async fn route(address: &str) -> Result<Route, String> {
    let output = run("/sbin/route", &["-n", "get", "-inet", address], None).await?;
    parse_route(&output)
}

fn parse_route(output: &str) -> Result<Route, String> {
    let field = |label: &str| {
        output
            .lines()
            .find_map(|line| line.trim().strip_prefix(label).map(str::trim))
    };
    let interface = field("interface:")
        .filter(|name| {
            ["en", "utun", "vlan", "bridge", "ppp"]
                .iter()
                .any(|prefix| numbered_interface(name, prefix))
        })
        .ok_or("当前没有可用的 IPv4 出口。")?;
    let mask = field("mask:").and_then(|text| text.parse::<Ipv4Addr>().ok());
    let prefix = mask.map_or_else(
        || {
            if field("destination:") == Some("default") {
                0
            } else {
                32
            }
        },
        |mask| u32::from(mask).leading_ones(),
    );
    Ok(Route {
        interface: interface.into(),
        gateway: field("gateway:").and_then(|raw| raw.parse().ok()),
        prefix,
    })
}

pub(super) async fn check_subnet_route(settings: &Settings, reuse: bool) -> Result<(), String> {
    for last in [2, 254] {
        let existing = route(&settings.address(last).to_string()).await?;
        if existing.prefix >= 16 && !(reuse && existing.interface == settings.interface_name) {
            return Err(format!(
                "现有局域网或 VPN 已为 {} 配置专用路由。",
                settings.subnet
            ));
        }
    }
    Ok(())
}

pub(super) async fn egress(settings: &Settings, ingress: &str) -> Result<Route, String> {
    let dns = if settings.local_dns() {
        "1.1.1.1".into()
    } else {
        settings.dns_server.to_string()
    };
    let (primary, secondary, dns_route) =
        tokio::try_join!(route("1.1.1.1"), route("8.8.8.8"), route(&dns))
            .map_err(|_| "无法读取 IPv4 出口或 DNS 路由。")?;
    if primary.interface != secondary.interface
        || primary.interface != dns_route.interface
        || primary.interface == ingress
    {
        return Err("公网 IPv4 与 DNS 需要通过同一个可用出口。".into());
    }
    match settings.egress {
        Egress::Internet => {}
        Egress::Tailscale => {
            let links = get_links().await?;
            let matching = numbered_interface(&primary.interface, "utun")
                && settings.tailscale_ip.is_some_and(|ip| {
                    links
                        .get(&primary.interface)
                        .is_some_and(|link| link.has_address(ip))
                });
            if !matching {
                return Err(
                    "当前 IPv4 出口未经过所选 Tailscale 隧道。请检查 Tailscale 出口和其他 VPN。"
                        .into(),
                );
            }
        }
    }
    Ok(primary)
}

pub(super) fn rules(
    ingress: &str,
    egress: &str,
    owns_forwarding: bool,
    settings: &Settings,
    relay: Option<u16>,
) -> String {
    let subnet = &settings.subnet;
    let gateway = settings.address(1);
    let broadcast = settings.address(255);
    let mut result =
        format!("nat on {egress} inet from {subnet} to any tagged LUZEFLOW_GW -> ({egress})\n");
    if let (Some(lan), Some(port)) = (&settings.lan, relay) {
        let prefix = format!("rdr pass on {ingress} inet proto {{ tcp, udp }} from {subnet} to");
        let target = format!("-> {gateway} port {port}");
        if lan.dns_port.is_some() {
            result.push_str(&format!("{prefix} {gateway} port 53 {target}\n"));
        }
        if lan.tailnet_port.is_some() {
            result.push_str(&format!("{prefix} 100.64.0.0/10 {target}\n"));
        }
        if lan.public_port.is_some() {
            result.insert_str(0,"table <lf_gw_direct> const { 0.0.0.0/8, 10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16, 224.0.0.0/3 }\n");
            result.push_str(&format!("{prefix} ! <lf_gw_direct> {target}\n"));
        }
    }
    result.push_str(&format!(
        "pass in quick on {ingress} inet proto udp from {{ 0.0.0.0, {subnet} }} port 68 to {{ 255.255.255.255, {broadcast}, {gateway} }} port 67 no state\n\
         block in quick on {ingress} inet from {gateway} to any\n\
         pass in quick on {ingress} inet proto icmp from {subnet} to {gateway} icmp-type echoreq no state\n\
         block in quick on {ingress} inet from any to self\n\
         block in quick on {ingress} inet from any to {{ 169.254.0.0/16, 224.0.0.0/4, 255.255.255.255 }}\n\
         pass in quick on {ingress} inet from {subnet} to ! {subnet} no state tag LUZEFLOW_GW\n\
         block in quick on {ingress} all\n\
         block in quick on ! {ingress} inet from any to {subnet}\n\
         pass out quick on {egress} inet from ({egress}) to any tagged LUZEFLOW_GW keep state (if-bound)\n\
         block out quick tagged LUZEFLOW_GW\n\
         block out quick on ! {ingress} inet from {subnet} to any\n"
    ));
    if owns_forwarding {
        result.push_str("pass out quick inet proto udp from 0.0.0.0 port 68 to 255.255.255.255 port 67 no state\n");
        result.push_str(&format!(
            "block out quick on ! {ingress} inet from ! self to any\n"
        ));
    }
    result
}

pub(super) async fn check_pf_anchors(redirect: bool) -> Result<(), String> {
    let (filter, nat) = tokio::try_join!(
        run(PFCTL, &["-s", "rules"], None),
        run(PFCTL, &["-s", "nat"], None)
    )?;
    if (redirect && !has_anchor(&nat, "rdr-anchor"))
        || !has_anchor(&filter, "anchor")
        || !has_anchor(&nat, "nat-anchor")
    {
        return Err("系统 PF 缺少网关所需的锚点，无法在保留现有防火墙规则的情况下启用。".into());
    }
    Ok(())
}

fn has_anchor(rules: &str, kind: &str) -> bool {
    for line in rules.lines().map(str::trim) {
        let mut parts = line.split_whitespace();
        let Some(action) = parts.next() else {
            continue;
        };
        if action == kind {
            return parts.next() == Some("\"com.apple/*\"")
                && matches!(parts.next(), None | Some("all"));
        }
        if matches!(action, "pass" | "block" | "nat" | "no" | "binat") {
            return false;
        }
    }
    false
}

pub(super) async fn load_pf(rules: &str) -> Result<(), String> {
    run(PFCTL, &["-a", ANCHOR, "-f", "-"], Some(rules))
        .await
        .map(|_| ())
}

pub(super) async fn run(
    program: &str,
    args: &[&str],
    input: Option<&str>,
) -> Result<String, String> {
    tokio::time::timeout(Duration::from_secs(3), async {
        let mut command = Command::new(program);
        command
            .args(args)
            .env_clear()
            .env("LC_ALL", "C")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn()?;
        if let Some(input) = input {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(input.as_bytes()).await?;
            }
        }
        child.wait_with_output().await
    })
    .await
    .map_err(|_| format!("{program} 响应超时。"))?
    .map_err(|_| format!("无法运行 {program}。"))
    .and_then(|output| {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            eprintln!("{program} {args:?}: {}", stderr.trim());
            return Err(format!("{program} 未能应用网关设置。"));
        }
        if program == PFCTL && args == ["-E"] {
            return Ok(format!("{stdout}{stderr}"));
        }
        Ok(stdout.into_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERFACES: &str = "en0: flags=1<UP>\n\tether 00:00:00:00:00:01\n\tinet 10.0.0.10 netmask 0xffffff00 broadcast 10.0.0.255\n\
        en1: flags=1<UP>\n\tether 00:00:00:00:00:02\n\
        en2: flags=1<UP>\n\tether 00:00:00:00:00:03\n\
        en3: flags=1<UP>\n\tether 00:00:00:00:00:04\n\
        bridge0: flags=1<UP>\n\tmember: en2 flags=1<LEARNING>\n\
        vlan20: flags=1<UP>\n\tether 00:00:00:00:00:02\n\tvlan: 20 parent interface: en1\n";
    const PORTS: &str = "Hardware Port: Ethernet Adapter (en0)\nDevice: en0\nHardware Port: USB 10/100/1000 LAN\nDevice: en1\n\
        Hardware Port: Ethernet Adapter (en2)\nDevice: en2\nHardware Port: Wi-Fi\nDevice: en3\n";

    #[test]
    fn inventory_distinguishes_dedicated_ports_and_tagged_parents() {
        let inventory = Inventory::parse(INTERFACES, PORTS);
        let candidates: Vec<_> = inventory
            .interfaces
            .iter()
            .map(|item| (item.name.as_str(), item.dedicated, item.supports_vlan))
            .collect();
        assert_eq!(
            candidates,
            [
                ("en0", false, true),
                ("en1", true, true),
                ("vlan20", true, false)
            ]
        );
        let mut settings = Settings {
            enabled: true,
            interface_name: "en0".into(),
            ..Settings::default()
        };
        assert!(inventory.preflight(&settings).is_err());
        settings.vlan_id = Some(20);
        assert!(inventory.preflight(&settings).is_ok());
        settings.interface_name = "en1".into();
        assert!(inventory.preflight(&settings).is_err());
        settings.interface_name = "en3".into();
        assert!(inventory.preflight(&settings).is_err());
    }

    #[test]
    fn only_a_real_existing_thunderbolt_bridge_can_reuse_its_gateway_address() {
        let text=format!("{INTERFACES}bridge0: flags=1<UP>\n  ether 02:00:00:00:00:01\n  inet 192.168.2.1 netmask 0xffffff00\n  inet 192.168.88.1 netmask 0xffffff00\n");
        let ports = format!("{PORTS}Hardware Port: Thunderbolt Bridge\nDevice: bridge0\n");
        let settings = Settings {
            enabled: true,
            interface_name: "bridge0".into(),
            lan: Some(Default::default()),
            subnet: "192.168.2.0/24".into(),
            ..Default::default()
        };
        assert!(Inventory::parse(&text, PORTS).preflight(&settings).is_err());
        assert!(Inventory::parse(&text, &ports).preflight(&settings).is_ok());
        let other = text.replace("192.168.2.1 ", "192.168.2.9 ");
        assert!(Inventory::parse(&other, &ports)
            .preflight(&settings)
            .is_err());
    }

    #[test]
    fn preflight_rejects_any_overlapping_subnet() {
        let interfaces =
            format!("{INTERFACES}utun1: flags=1<UP>\n\tinet 192.168.1.1 netmask 0xffff0000\n");
        let settings = Settings {
            enabled: true,
            interface_name: "en1".into(),
            ..Settings::default()
        };
        assert!(Inventory::parse(&interfaces, PORTS)
            .preflight(&settings)
            .is_err());
    }

    #[tokio::test]
    async fn thunderbolt_rules_parse_without_loading_pf() {
        let settings = Settings {
            interface_name: "bridge0".into(),
            subnet: "192.168.2.0/24".into(),
            lan: Some(crate::gateway::Lan {
                tailnet_port: Some(1080),
                public_port: Some(7890),
                dns_port: Some(1053),
                ..Default::default()
            }),
            dns_server: Ipv4Addr::new(192, 168, 2, 1),
            ..Default::default()
        };
        let rules = rules("bridge0", "en0", true, &settings, Some(52345));
        assert!(rules.contains("to 192.168.2.1 port 53 -> 192.168.2.1 port 52345"));
        assert!(rules.contains("to 100.64.0.0/10 -> 192.168.2.1 port 52345"));
        assert!(rules.contains("to ! <lf_gw_direct>"));
        assert!(!rules.contains("192.168.55."));
        run(PFCTL, &["-n", "-f", "-"], Some(&rules)).await.unwrap();
    }

    #[test]
    fn firewall_only_nats_marked_lan_traffic_on_the_chosen_uplink() {
        let rules = rules("vlan90", "utun12", true, &Settings::default(), None);
        assert!(
            rules.starts_with("nat on utun12 inet from 192.168.55.0/24 to any tagged LUZEFLOW_GW")
        );
        assert!(rules.contains("block in quick on vlan90 all"));
        assert!(rules.contains("keep state (if-bound)\nblock out quick tagged LUZEFLOW_GW"));
        assert!(rules.contains("block out quick on ! vlan90 inet from 192.168.55.0/24"));
        assert!(!rules.contains("bridge0"));
        assert!(has_anchor("anchor \"com.apple/*\" all\n", "anchor"));
        assert!(has_anchor(
            "scrub-anchor \"com.apple/*\" all fragment reassemble\nanchor \"com.apple/*\" all\n",
            "anchor"
        ));
        assert!(!has_anchor(
            "pass quick all\nanchor \"com.apple/*\" all\n",
            "anchor"
        ));
    }

    #[test]
    fn reads_local_address_of_point_to_point_tailscale_interface() {
        let links = parse_links("utun3: flags=8051<UP,POINTOPOINT,RUNNING>\n\tinet 100.65.1.3 --> 100.65.1.3 netmask 0xffffffff\n");
        assert!(links["utun3"].has_address(Ipv4Addr::new(100, 65, 1, 3)));
    }

    #[test]
    fn distinguishes_upstream_changes_on_the_same_interface() {
        let dump = "destination: default\n   gateway: 10.0.0.1\n interface: en0\n";
        let before = parse_route(dump).unwrap();
        let after = parse_route(&dump.replace("10.0.0.1", "10.0.0.2")).unwrap();
        assert_ne!(before, after);
        assert_eq!(before.prefix, 0);
        assert_eq!(
            parse_route("destination: 192.168.55.0\nmask: 255.255.255.0\ninterface: utun2\n")
                .unwrap()
                .prefix,
            24
        );
    }
}
