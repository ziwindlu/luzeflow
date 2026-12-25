mod leases;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::Lan;

const COOKIE: [u8; 4] = [99, 130, 83, 99];

const OFFER_SECONDS: u64 = 60;

#[derive(Clone, Copy)]
enum RequestKind {
    Discover,
    Request,
    Decline,
    Release,
    Inform,
}

struct Request<'a> {
    header: &'a [u8],
    kind: RequestKind,
    mac: [u8; 6],
    client_ip: Ipv4Addr,
    requested: Option<Ipv4Addr>,
    server: Option<Ipv4Addr>,
}

impl<'a> Request<'a> {
    fn parse(packet: &'a [u8]) -> Option<Self> {
        let header = packet.get(..240)?;
        if header[..4] != [1, 1, 6, 0] || header[24..28] != [0; 4] || header[236..240] != COOKIE {
            return None;
        }
        let mac: [u8; 6] = header[28..34].try_into().ok()?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        let mut remaining = &packet[240..];
        let mut kind = None;
        let mut server = None;
        let mut requested = None;
        loop {
            let (&code, rest) = remaining.split_first()?;
            match code {
                0 => remaining = rest,
                255 => break,
                _ => {
                    let (&length, data) = rest.split_first()?;
                    let (option, rest) = data.split_at_checked(usize::from(length))?;
                    match (code, option) {
                        (53, &[value]) if kind.is_none() => kind = Some(value),
                        (50, &[first, second, third, last]) if requested.is_none() => {
                            requested = Some(Ipv4Addr::new(first, second, third, last));
                        }
                        (54, &[first, second, third, last]) if server.is_none() => {
                            server = Some(Ipv4Addr::new(first, second, third, last));
                        }
                        (50 | 53 | 54, _) => return None,
                        _ => {}
                    }
                    remaining = rest;
                }
            }
        }
        let kind = match kind? {
            1 => RequestKind::Discover,
            3 => RequestKind::Request,
            4 => RequestKind::Decline,
            7 => RequestKind::Release,
            8 => RequestKind::Inform,
            _ => return None,
        };
        let bytes: [u8; 4] = header[12..16].try_into().ok()?;
        Some(Self {
            header,
            kind,
            mac,
            client_ip: Ipv4Addr::from(bytes),
            requested,
            server,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
struct Lease<T> {
    client: Option<[u8; 6]>,
    address: Ipv4Addr,
    expires: T,
}

pub(super) struct Server {
    gateway: Ipv4Addr,
    lan: Lan,
    dns: Ipv4Addr,
    leases: Vec<Lease<Instant>>,
    path: PathBuf,
}

pub(super) struct Response {
    pub to: Ipv4Addr,
    pub bytes: Vec<u8>,
}

impl Server {
    fn handle(&mut self, packet: &[u8], source: Ipv4Addr, now: Instant) -> Option<Response> {
        let request = Request::parse(packet)?;
        if request.server.is_some_and(|server| server != self.gateway)
            || (!request.client_ip.is_unspecified() && request.client_ip != source)
        {
            return None;
        }
        self.leases.retain(|lease| lease.expires > now);
        let current = self
            .leases
            .iter()
            .find(|lease| lease.client == Some(request.mac));
        match request.kind {
            RequestKind::Discover => {
                let address = current.map(|lease| lease.address).or_else(|| {
                    request
                        .requested
                        .filter(|address| self.available(*address, request.mac))
                        .or_else(|| {
                            (self.lan.pool_start..=self.lan.pool_end)
                                .map(|last| {
                                    let mut ip = self.gateway.octets();
                                    ip[3] = last;
                                    Ipv4Addr::from(ip)
                                })
                                .find(|address| self.available(*address, request.mac))
                        })
                })?;
                if current.is_none() {
                    self.reserve(
                        request.mac,
                        address,
                        now + Duration::from_secs(OFFER_SECONDS),
                    );
                }
                Some(self.reply(&request, 2, address, true))
            }
            RequestKind::Request => {
                let address = if request.client_ip.is_unspecified() {
                    request.requested?
                } else {
                    request.client_ip
                };
                if !self.available(address, request.mac) {
                    return Some(self.reply(&request, 6, Ipv4Addr::UNSPECIFIED, false));
                }
                self.reserve(
                    request.mac,
                    address,
                    now + Duration::from_secs(u64::from(self.lan.lease_hours) * 3600),
                );
                Some(self.reply(&request, 5, address, true))
            }
            RequestKind::Decline => {
                if let Some(lease) = self.leases.iter_mut().find(|lease| {
                    lease.client == Some(request.mac) && Some(lease.address) == request.requested
                }) {
                    lease.client = None;
                    lease.expires = now + Duration::from_secs(120);
                }
                None
            }
            RequestKind::Release => {
                self.leases.retain(|lease| {
                    lease.client != Some(request.mac) || lease.address != request.client_ip
                });
                None
            }
            RequestKind::Inform => is_client_address(self.gateway, request.client_ip)
                .then(|| self.reply(&request, 5, Ipv4Addr::UNSPECIFIED, false)),
        }
    }

    fn available(&self, address: Ipv4Addr, client: [u8; 6]) -> bool {
        let [_, _, _, last] = address.octets();
        is_client_address(self.gateway, address)
            && (self.lan.pool_start..=self.lan.pool_end).contains(&last)
            && !self
                .leases
                .iter()
                .any(|lease| lease.address == address && lease.client != Some(client))
    }

    fn reserve(&mut self, client: [u8; 6], address: Ipv4Addr, expires: Instant) {
        self.leases.retain(|lease| lease.client != Some(client));
        self.leases.push(Lease {
            client: Some(client),
            address,
            expires,
        });
    }

    fn reply(&self, request: &Request<'_>, kind: u8, address: Ipv4Addr, lease: bool) -> Response {
        let broadcast =
            kind == 6 || request.client_ip.is_unspecified() || request.header[10] & 128 != 0;
        let mut bytes = vec![0; 240];
        bytes[..3].copy_from_slice(&[2, 1, 6]);
        bytes[4..8].copy_from_slice(&request.header[4..8]);
        bytes[10..16].copy_from_slice(&request.header[10..16]);
        if kind == 6 {
            bytes[10] |= 128;
            bytes[12..16].fill(0);
        }
        bytes[16..20].copy_from_slice(&address.octets());
        bytes[28..34].copy_from_slice(&request.mac);
        bytes[236..240].copy_from_slice(&COOKIE);
        bytes.extend_from_slice(&[53, 1, kind, 54, 4]);
        bytes.extend_from_slice(&self.gateway.octets());
        if kind != 6 {
            bytes.extend_from_slice(&[1, 4, 255, 255, 255, 0, 3, 4]);
            bytes.extend_from_slice(&self.gateway.octets());
            bytes.extend_from_slice(&[6, 4]);
            bytes.extend_from_slice(&self.dns.octets());
            let domain = &self.lan.search_domain;
            if !domain.is_empty() {
                bytes.extend_from_slice(&[15, domain.len() as u8]);
                bytes.extend_from_slice(domain.as_bytes());
                // RFC 3397 encodes each search suffix as a DNS name, including the root.
                bytes.extend_from_slice(&[119, (domain.len() + 2) as u8]);
                for label in domain.split('.') {
                    bytes.push(label.len() as u8);
                    bytes.extend_from_slice(label.as_bytes());
                }
                bytes.push(0);
            }
        }
        if lease {
            bytes.extend_from_slice(&[51, 4]);
            bytes.extend_from_slice(&(u32::from(self.lan.lease_hours) * 3600).to_be_bytes());
        }
        bytes.push(255);
        bytes.resize(bytes.len().max(300), 0);
        Response {
            to: if broadcast {
                Ipv4Addr::BROADCAST
            } else {
                request.client_ip
            },
            bytes,
        }
    }
}

fn is_client_address(gateway: Ipv4Addr, address: Ipv4Addr) -> bool {
    let [first, second, third, last] = address.octets();
    [first, second, third] == gateway.octets()[..3] && (2..=254).contains(&last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(kind: u8, device: u8, options: &[u8]) -> Vec<u8> {
        let mut packet = vec![0; 240];
        packet[..4].copy_from_slice(&[1, 1, 6, 0]);
        packet[4..8].copy_from_slice(&[1, 2, 3, 4]);
        packet[28..34].copy_from_slice(&[2, 0, 0, 0, 0, device]);
        packet[236..240].copy_from_slice(&COOKIE);
        packet.extend_from_slice(&[53, 1, kind]);
        packet.extend_from_slice(options);
        packet.push(255);
        packet
    }

    #[test]
    fn offers_custom_pool_with_search_and_dns_and_renews() {
        let dir = tempfile::tempdir().unwrap();
        let gateway = Ipv4Addr::new(192, 168, 2, 1);
        let lan = Lan {
            pool_start: 50,
            pool_end: 50,
            lease_hours: 12,
            search_domain: "lab.ts.net".into(),
            ..Default::default()
        };
        let mut server =
            Server::with_lan(gateway, dir.path().join("leases.json"), gateway, lan).unwrap();
        let now = Instant::now();
        let offer = server
            .handle(&packet(1, 1, &[]), Ipv4Addr::UNSPECIFIED, now)
            .unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 2, 50]);
        for option in [
            &[3, 4, 192, 168, 2, 1][..],
            &[6, 4, 192, 168, 2, 1],
            &[51, 4, 0, 0, 168, 192],
            b"\x0f\x0alab.ts.net",
            b"\x77\x0c\x03lab\x02ts\x03net\0",
        ] {
            assert!(offer
                .bytes
                .windows(option.len())
                .any(|bytes| bytes == option));
        }
        assert_eq!(offer.bytes.last(), Some(&255));
        assert!(server
            .handle(&packet(1, 2, &[]), Ipv4Addr::UNSPECIFIED, now)
            .is_none());
        let mut renewal = packet(3, 1, &[]);
        renewal[12..16].copy_from_slice(&[192, 168, 2, 50]);
        let reply = server
            .handle(&renewal, Ipv4Addr::new(192, 168, 2, 50), now)
            .unwrap();
        assert_eq!(reply.bytes[242], 5);
    }

    #[test]
    fn offers_distinct_leases_and_acks_selected_address() {
        let directory = tempfile::tempdir().unwrap();
        let mut server = Server::persistent(
            Ipv4Addr::new(9, 9, 9, 9),
            directory.path().join("leases.json"),
        )
        .unwrap();
        let now = Instant::now();
        let offer = server
            .handle(&packet(1, 1, &[]), Ipv4Addr::UNSPECIFIED, now)
            .unwrap();
        assert_eq!(offer.to, Ipv4Addr::BROADCAST);
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 20]);
        let offer = server
            .handle(&packet(1, 2, &[]), Ipv4Addr::UNSPECIFIED, now)
            .unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 21]);
        let request = packet(3, 1, &[50, 4, 192, 168, 55, 20, 54, 4, 192, 168, 55, 1]);
        let ack = server.handle(&request, Ipv4Addr::UNSPECIFIED, now).unwrap();
        assert_eq!(&ack.bytes[240..243], &[53, 1, 5]);
        assert_eq!(&ack.bytes[16..20], &[192, 168, 55, 20]);
        assert!(ack
            .bytes
            .windows(6)
            .any(|bytes| bytes == [6, 4, 9, 9, 9, 9]));
        let conflict = packet(3, 3, &[50, 4, 192, 168, 55, 20]);
        let nak = server
            .handle(&conflict, Ipv4Addr::UNSPECIFIED, now)
            .unwrap();
        assert_eq!(nak.bytes[242], 6);
    }

    #[test]
    fn discards_other_servers_relays_and_truncated_options() {
        let directory = tempfile::tempdir().unwrap();
        let mut server = Server::persistent(
            Ipv4Addr::new(1, 1, 1, 1),
            directory.path().join("leases.json"),
        )
        .unwrap();
        let now = Instant::now();
        let mut relay = packet(1, 1, &[]);
        relay[24] = 10;
        for invalid in [
            relay,
            packet(1, 1, &[54, 4, 192, 168, 55, 2]),
            packet(1, 1, &[50, 4, 192]),
        ] {
            assert!(server
                .handle(&invalid, Ipv4Addr::UNSPECIFIED, now)
                .is_none());
        }
        assert!(server.leases.is_empty());
    }

    #[test]
    fn renews_existing_lease_and_reuses_expired_offer() {
        let directory = tempfile::tempdir().unwrap();
        let mut server = Server::persistent(
            Ipv4Addr::new(1, 1, 1, 1),
            directory.path().join("leases.json"),
        )
        .unwrap();
        let now = Instant::now();
        server
            .handle(&packet(1, 1, &[]), Ipv4Addr::UNSPECIFIED, now)
            .unwrap();
        let later = now + Duration::from_secs(61);
        let offer = server
            .handle(&packet(1, 2, &[]), Ipv4Addr::UNSPECIFIED, later)
            .unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 20]);
        let mut renewal = packet(3, 2, &[]);
        renewal[12..16].copy_from_slice(&[192, 168, 55, 20]);
        let ip = Ipv4Addr::new(192, 168, 55, 20);
        assert!(server
            .handle(&renewal, Ipv4Addr::UNSPECIFIED, later)
            .is_none());
        assert_eq!(server.handle(&renewal, ip, later).unwrap().to, ip);
    }

    #[test]
    fn acknowledged_lease_survives_restart_and_release() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("leases.json");
        let dns = Ipv4Addr::new(1, 1, 1, 1);
        let source = Ipv4Addr::UNSPECIFIED;
        let address = [192, 168, 55, 20];
        let request = packet(3, 1, &[50, 4, 192, 168, 55, 20]);
        let mut server = Server::persistent(dns, path.clone()).unwrap();
        let ack = server
            .handle_durable(&request, source, Instant::now())
            .unwrap()
            .unwrap();
        assert_eq!(ack.bytes[242], 5);
        drop(server);

        let mut server = Server::persistent(dns, path.clone()).unwrap();
        let after_offer = Instant::now() + Duration::from_secs(OFFER_SECONDS + 1);
        let nak = server
            .handle_durable(
                &packet(3, 2, &[50, 4, 192, 168, 55, 20]),
                source,
                after_offer,
            )
            .unwrap()
            .unwrap();
        assert_eq!(nak.bytes[242], 6);
        let offer = server
            .handle_durable(&packet(1, 2, &[]), source, after_offer)
            .unwrap()
            .unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 21]);
        let mut release = packet(7, 1, &[]);
        release[12..16].copy_from_slice(&address);
        assert!(server
            .handle_durable(&release, address.into(), after_offer)
            .unwrap()
            .is_none());
        drop(server);

        let mut server = Server::persistent(dns, path).unwrap();
        let offer = server
            .handle_durable(&packet(1, 3, &[]), source, Instant::now())
            .unwrap()
            .unwrap();
        assert_eq!(&offer.bytes[16..20], &address);
    }

    #[test]
    fn failed_lease_write_returns_no_ack_and_rolls_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("leases.json");
        let mut server = Server::persistent(Ipv4Addr::LOCALHOST, path.clone()).unwrap();
        std::fs::create_dir(&path).unwrap();
        let request = packet(3, 1, &[50, 4, 192, 168, 55, 20]);
        assert!(server
            .handle_durable(&request, Ipv4Addr::UNSPECIFIED, Instant::now())
            .is_err());
        assert!(server.leases.is_empty());
        std::fs::remove_dir(&path).unwrap();
        let other = packet(3, 2, &[50, 4, 192, 168, 55, 20]);
        let ack = server
            .handle_durable(&other, Ipv4Addr::UNSPECIFIED, Instant::now())
            .unwrap()
            .unwrap();
        assert_eq!(ack.bytes[242], 5);
    }

    #[cfg(unix)]
    #[test]
    fn repeated_discover_keeps_the_existing_private_file() {
        use std::os::unix::fs::MetadataExt;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("leases.json");
        let mut server = Server::persistent(Ipv4Addr::LOCALHOST, path.clone()).unwrap();
        let discover = packet(1, 1, &[]);
        let now = Instant::now();
        let offered = server
            .handle_durable(&discover, Ipv4Addr::UNSPECIFIED, now)
            .unwrap()
            .unwrap();
        let first = std::fs::metadata(&path).unwrap();
        assert_eq!(first.mode() & 0o777, 0o600);
        let repeated = server
            .handle_durable(
                &discover,
                Ipv4Addr::UNSPECIFIED,
                now + Duration::from_secs(1),
            )
            .unwrap()
            .unwrap();
        assert_eq!(offered.bytes, repeated.bytes);
        assert_eq!(std::fs::metadata(&path).unwrap().ino(), first.ino());
    }
}
