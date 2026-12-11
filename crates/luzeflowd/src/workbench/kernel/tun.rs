use std::collections::HashSet;
use std::os::fd::RawFd;

use serde_yaml_ng::{Mapping, Value};

use super::ActiveConfig;

const FAKE_IP_RANGE: &str = "198.18.0.1/16";
const IPV4_ADDRESS: &str = "198.18.0.1/30";
const IPV6_ADDRESS: &str = "fdfe:dcba:9876::1/126";
const MTU: u16 = 1500;

pub(super) struct TunSession {
    descriptor: RawFd,
    device: String,
    uplink: String,
    ipv6: bool,
}

impl TunSession {
    pub(super) fn apply(&self, mapping: &mut Mapping) -> Result<(), String> {
        let mut names: HashSet<String> =
            ["DIRECT", "REJECT", "REJECT-DROP", "PASS", "GLOBAL", "RULES"]
                .into_iter()
                .map(str::to_owned)
                .collect();
        for key in ["proxies", "proxy-groups"] {
            if let Some(entries) = mapping.get_mut(key).and_then(Value::as_sequence_mut) {
                for entry in entries.iter_mut().filter_map(Value::as_mapping_mut) {
                    entry.retain(|key, _| {
                        !key.as_str().is_some_and(|key| {
                            key.replace('_', "-").eq_ignore_ascii_case("interface-name")
                        })
                    });
                    if let Some(name) = entry.get("name").and_then(Value::as_str) {
                        names.insert(name.to_owned());
                    }
                }
            }
        }
        if let Some(providers) = mapping
            .get_mut("proxy-providers")
            .and_then(Value::as_mapping_mut)
        {
            for provider in providers.values_mut() {
                inherit_provider_interface(provider)?;
            }
        }

        let dns = mapping
            .entry("dns".into())
            .or_insert(Value::Mapping(Mapping::new()));
        let dns = dns
            .as_mapping_mut()
            .ok_or("External TUN requires a DNS mapping")?;
        if let Some(range) = dns.get("fake-ip-range") {
            if !range.is_null() && !matches!(range.as_str(), Some("" | FAKE_IP_RANGE)) {
                return Err(format!(
                    "External TUN requires DNS fake-ip-range {FAKE_IP_RANGE}"
                ));
            }
        }
        for key in [
            "nameserver",
            "fallback",
            "default-nameserver",
            "proxy-server-nameserver",
            "direct-nameserver",
            "nameserver-policy",
            "proxy-server-nameserver-policy",
        ] {
            if let Some(servers) = dns.get(key) {
                validate_dns_interfaces(servers, &self.uplink, &names)?;
            }
        }
        dns.shift_remove("listen");
        dns.insert("fake-ip-range".into(), FAKE_IP_RANGE.into());

        mapping.insert("interface-name".into(), self.uplink.as_str().into());
        mapping.insert("ipv6".into(), self.ipv6.into());
        let addresses: Vec<&str> = if self.ipv6 {
            vec![IPV6_ADDRESS]
        } else {
            vec![]
        };
        let tun = Mapping::from_iter([
            ("enable".into(), true.into()),
            ("device".into(), self.device.as_str().into()),
            ("file-descriptor".into(), self.descriptor.into()),
            ("stack".into(), "gvisor".into()),
            ("mtu".into(), MTU.into()),
            ("inet6-address".into(), addresses.into()),
            ("auto-route".into(), false.into()),
            ("auto-detect-interface".into(), false.into()),
            ("dns-hijack".into(), Value::Sequence(vec![])),
            ("recvmsgx".into(), false.into()),
        ]);
        mapping.insert("tun".into(), tun.into());
        Ok(())
    }

    pub(super) fn matches(&self, config: &ActiveConfig) -> bool {
        let tun = &config.tun;
        config.interface == self.uplink
            && tun["enable"] == true
            && tun["device"] == self.device
            && tun["file-descriptor"] == self.descriptor
            && tun["stack"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("gvisor"))
            && tun["mtu"] == MTU
            && tun["auto-route"] == false
            && tun["auto-detect-interface"] == false
            && tun["dns-hijack"].as_array().is_some_and(Vec::is_empty)
            && tun["inet4-address"] == serde_json::json!([IPV4_ADDRESS])
            && if self.ipv6 {
                tun["inet6-address"] == serde_json::json!([IPV6_ADDRESS])
            } else {
                tun.get("inet6-address").map_or(true, |addresses| {
                    addresses.as_array().is_some_and(Vec::is_empty)
                })
            }
    }
}

fn provider_option<'a>(
    mapping: &'a mut Mapping,
    name: &str,
    default: Value,
) -> Result<&'a mut Value, String> {
    let mut keys = mapping.keys().filter(|key| {
        key.as_str()
            .is_some_and(|key| key.eq_ignore_ascii_case(name))
    });
    let key = keys.next().cloned().unwrap_or_else(|| name.into());
    if keys.next().is_some() {
        return Err("Ambiguous Clash Meta proxy provider override".into());
    }
    Ok(mapping.entry(key).or_insert(default))
}

fn inherit_provider_interface(provider: &mut Value) -> Result<(), String> {
    let provider = provider
        .as_mapping_mut()
        .ok_or("Invalid Clash Meta proxy provider")?;
    let options = provider_option(provider, "override", Mapping::new().into())?
        .as_mapping_mut()
        .ok_or("Invalid Clash Meta proxy provider override")?;
    options.insert("interface-name".into(), "".into());
    if options.keys().any(|key| {
        key.as_str()
            .is_some_and(|key| key.eq_ignore_ascii_case("override-expr"))
    }) {
        let expressions = provider_option(options, "override-expr", Value::Sequence(vec![]))?
            .as_sequence_mut()
            .ok_or("Invalid Clash Meta proxy provider override expressions")?;
        expressions.push(r#".["interface-name"] = """#.into());
    }
    Ok(())
}

fn validate_dns_interfaces(
    value: &Value,
    uplink: &str,
    names: &HashSet<String>,
) -> Result<(), String> {
    if let Some(server) = value.as_str() {
        let (address, fragment) = server.split_once('#').unwrap_or((server, ""));
        if let Some((scheme, interface)) = address.split_once("://") {
            if scheme.eq_ignore_ascii_case("dhcp") && interface != uplink && interface != "system" {
                return Err(
                    "External TUN requires DHCP nameservers to use its physical uplink".into(),
                );
            }
        }
        if fragment.contains('%')
            || fragment.split('&').any(|option| {
                !option.is_empty()
                    && !option.contains('=')
                    && option != uplink
                    && !names.contains(option)
            })
        {
            return Err("External TUN requires DNS selectors to use a configured proxy or its physical uplink".into());
        }
    } else if let Some(entries) = value.as_sequence() {
        for entry in entries {
            validate_dns_interfaces(entry, uplink, names)?;
        }
    } else if let Some(entries) = value.as_mapping() {
        for entry in entries.values() {
            validate_dns_interfaces(entry, uplink, names)?;
        }
    }
    Ok(())
}

pub(super) fn expand_merges(value: &mut Value) -> Result<(), String> {
    match value {
        Value::Mapping(mapping) => {
            for entry in mapping.values_mut() {
                expand_merges(entry)?;
            }
            if mapping.contains_key("<<") {
                value
                    .apply_merge()
                    .map_err(|_| "Invalid Clash Meta YAML merge")?;
            }
        }
        Value::Sequence(entries) => {
            for entry in entries {
                expand_merges(entry)?;
            }
        }
        Value::Tagged(tagged) => expand_merges(&mut tagged.value)?,
        _ => {}
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod darwin {
    use std::fs;
    use std::io;
    use std::os::fd::{AsRawFd, BorrowedFd};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use tokio::process::Command;

    use super::TunSession;

    const INSTALLED_BINARY: &str = "/Library/PrivilegedHelperTools/dev.luzeflow.network-clash-meta";

    pub(in super::super) fn installed_binary() -> Result<&'static Path, String> {
        if unsafe { libc::geteuid() == 0 || libc::geteuid() != libc::getuid() } {
            return Err("The external TUN kernel must run as the ordinary daemon user".into());
        }
        let binary = Path::new(INSTALLED_BINARY);
        for path in binary.ancestors() {
            let metadata = fs::symlink_metadata(path).map_err(|_| {
                "Could not inspect the installed external TUN kernel or its directory"
            })?;
            let trusted = metadata.uid() == 0 && metadata.mode() & 0o022 == 0;
            let expected_type = if path == binary {
                metadata.is_file() && metadata.mode() & 0o6000 == 0 && metadata.mode() & 0o111 != 0
            } else {
                metadata.is_dir()
            };
            if !trusted || !expected_type {
                return Err("The installed external TUN kernel or its directory has unsafe ownership, type or permissions".into());
            }
        }
        Ok(binary)
    }

    pub(in super::super) fn verify_device(fd: BorrowedFd<'_>, device: &str) -> Result<(), String> {
        let mut name = [0u8; libc::IFNAMSIZ];
        let mut length = name.len() as libc::socklen_t;
        let result = unsafe {
            libc::getsockopt(
                fd.as_raw_fd(),
                libc::SYSPROTO_CONTROL,
                libc::UTUN_OPT_IFNAME,
                name.as_mut_ptr().cast(),
                &mut length,
            )
        };
        let name = name
            .get(..length as usize)
            .and_then(|bytes| bytes.strip_suffix(&[0]));
        if result != 0 || name != Some(device.as_bytes()) {
            return Err(
                "The external descriptor does not identify the authorized utun device".into(),
            );
        }
        Ok(())
    }

    fn numbered_interface(name: &str, prefix: &str) -> bool {
        name.len() < libc::IFNAMSIZ
            && name.strip_prefix(prefix).is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            })
    }

    impl TunSession {
        pub(in super::super) fn inherit(
            command: &mut Command,
            fd: BorrowedFd<'_>,
            device: &str,
            uplink: &str,
            ipv6: bool,
        ) -> Result<Self, String> {
            if !numbered_interface(device, "utun") || !numbered_interface(uplink, "en") {
                return Err(
                    "External TUN requires a utun device and a physical en interface".into(),
                );
            }
            let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
            if flags < 0 || flags & libc::FD_CLOEXEC == 0 {
                return Err(
                    "The external TUN descriptor must be close-on-exec in the daemon".into(),
                );
            }
            let duplicate = || {
                fd.try_clone_to_owned()
                    .map_err(|_| "Could not duplicate the external TUN descriptor")
            };
            let source = duplicate()?;
            let reserved = duplicate()?;
            let descriptor = reserved.as_raw_fd();
            unsafe {
                command.pre_exec(move || {
                    if libc::dup2(source.as_raw_fd(), reserved.as_raw_fd()) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            Ok(Self {
                descriptor,
                device: device.into(),
                uplink: uplink.into(),
                ipv6,
            })
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) use darwin::{installed_binary, verify_device};
