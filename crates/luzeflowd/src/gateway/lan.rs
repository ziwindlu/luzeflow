use super::{Egress, Settings};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Lan {
    pub pool_start: u8,
    pub pool_end: u8,
    pub lease_hours: u8,
    #[serde(default)]
    pub search_domain: String,
    #[serde(default)]
    pub tailnet_port: Option<u16>,
    #[serde(default)]
    pub public_port: Option<u16>,
    #[serde(default)]
    pub dns_port: Option<u16>,
    #[serde(default)]
    pub always_on: bool,
}

impl Default for Lan {
    fn default() -> Self {
        Self {
            pool_start: 20,
            pool_end: 199,
            lease_hours: 1,
            search_domain: String::new(),
            tailnet_port: None,
            public_port: None,
            dns_port: None,
            always_on: false,
        }
    }
}

impl Lan {
    pub fn validate(&self, settings: &Settings) -> Result<(), &'static str> {
        if self.pool_start < 2
            || self.pool_start > self.pool_end
            || self.pool_end > 254
            || !(1..=24).contains(&self.lease_hours)
        {
            return Err("DHCP 地址池尾号必须为 2 至 254，租期为 1 至 24 小时。");
        }
        if !self.search_domain.is_empty()
            && (self.search_domain.len() > 120
                || self.search_domain.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
        {
            return Err("请填写有效的 DNS 搜索域，最长 120 字节。");
        }
        if [self.tailnet_port, self.public_port, self.dns_port]
            .into_iter()
            .flatten()
            .any(|port| port < 1024)
            || self.dns_port.is_some_and(|port| {
                self.tailnet_port == Some(port) || self.public_port == Some(port)
            })
        {
            return Err("本机服务端口须为 1024 至 65535，DNS 与 SOCKS5 端口须分开。");
        }
        if settings.egress == Egress::Tailscale && (self.always_on || self.redirect()) {
            return Err("沿用系统 Tailscale 出口时请关闭常驻与本机分流。");
        }
        Ok(())
    }

    pub fn redirect(&self) -> bool {
        self.tailnet_port.is_some() || self.public_port.is_some() || self.dns_port.is_some()
    }
}

impl Settings {
    pub fn address(&self, last: u8) -> Ipv4Addr {
        let mut address = self
            .subnet
            .split('/')
            .next()
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
            .unwrap_or(Ipv4Addr::UNSPECIFIED)
            .octets();
        address[3] = last;
        address.into()
    }

    pub fn local_dns(&self) -> bool {
        self.lan.as_ref().is_some_and(|lan| lan.dns_port.is_some())
    }

    pub fn resident(&self) -> bool {
        self.lan.as_ref().is_some_and(|lan| lan.always_on)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_requires_explicit_lan_and_canonical_private_network() {
        let mut settings = Settings {
            enabled: true,
            interface_name: "bridge0".into(),
            subnet: "192.168.2.0/24".into(),
            ..Default::default()
        };
        assert!(settings.validate().is_err());
        settings.lan = Some(Lan {
            search_domain: "example.ts.net".into(),
            ..Default::default()
        });
        assert!(settings.validate().is_ok());
        for bad in [
            "100.64.0.0/24",
            "192.168.2.1/24",
            "10.0.0.0/16",
            "192.168.2.0/24\n",
        ] {
            settings.subnet = bad.into();
            assert!(settings.validate().is_err());
        }
        settings.subnet = "10.20.30.0/24".into();
        settings.dns_server = settings.address(1);
        assert!(settings.validate().is_err());
        settings.lan.as_mut().unwrap().dns_port = Some(1053);
        assert!(settings.validate().is_ok());
        settings.lan.as_mut().unwrap().search_domain = "a..b".into();
        assert!(settings.validate().is_err());
    }
}
