use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use super::GATEWAY_IP;

const COOKIE: [u8; 4] = [99, 130, 83, 99];
const POOL: std::ops::RangeInclusive<u8> = 20..=199;
const LEASE_SECONDS: u32 = 3600;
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
        if header[..4] != [1, 1, 6, 0]
            || header[24..28] != [0; 4]
            || header[236..240] != COOKIE
        {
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

struct Lease {
    client: Option<[u8; 6]>,
    address: Ipv4Addr,
    expires: Instant,
}

pub(super) struct Server {
    dns: Ipv4Addr,
    leases: Vec<Lease>,
}

pub(super) struct Response {
    pub to: Ipv4Addr,
    pub bytes: Vec<u8>,
}

impl Server {
    pub fn new(dns: Ipv4Addr) -> Self {
        Self { dns, leases: Vec::new() }
    }

    pub fn handle(&mut self, packet: &[u8], source: Ipv4Addr, now: Instant) -> Option<Response> {
        let request = Request::parse(packet)?;
        if request.server.is_some_and(|server| server != GATEWAY_IP)
            || (!request.client_ip.is_unspecified() && request.client_ip != source)
        {
            return None;
        }
        self.leases.retain(|lease| lease.expires > now);
        let current = self.leases.iter().find(|lease| lease.client == Some(request.mac));
        match request.kind {
            RequestKind::Discover => {
                let address = current.map(|lease| lease.address).or_else(|| {
                    request.requested
                        .filter(|address| self.available(*address, request.mac))
                        .or_else(|| POOL.map(|last| Ipv4Addr::new(192, 168, 55, last))
                            .find(|address| self.available(*address, request.mac)))
                })?;
                if current.is_none() {
                    self.reserve(request.mac, address, now + Duration::from_secs(OFFER_SECONDS));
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
                self.reserve(request.mac, address, now + Duration::from_secs(u64::from(LEASE_SECONDS)));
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
            RequestKind::Inform => {
                is_client_address(request.client_ip)
                    .then(|| self.reply(&request, 5, Ipv4Addr::UNSPECIFIED, false))
            }
        }
    }

    fn available(&self, address: Ipv4Addr, client: [u8; 6]) -> bool {
        let [_, _, _, last] = address.octets();
        is_client_address(address) && POOL.contains(&last) && !self.leases.iter().any(|lease| {
            lease.address == address && lease.client != Some(client)
        })
    }

    fn reserve(&mut self, client: [u8; 6], address: Ipv4Addr, expires: Instant) {
        self.leases.retain(|lease| lease.client != Some(client));
        self.leases.push(Lease { client: Some(client), address, expires });
    }

    fn reply(&self, request: &Request<'_>, kind: u8, address: Ipv4Addr, lease: bool) -> Response {
        let broadcast = kind == 6 || request.client_ip.is_unspecified() || request.header[10] & 128 != 0;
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
        bytes.extend_from_slice(&GATEWAY_IP.octets());
        if kind != 6 {
            bytes.extend_from_slice(&[1, 4, 255, 255, 255, 0, 3, 4]);
            bytes.extend_from_slice(&GATEWAY_IP.octets());
            bytes.extend_from_slice(&[6, 4]);
            bytes.extend_from_slice(&self.dns.octets());
        }
        if lease {
            bytes.extend_from_slice(&[51, 4]);
            bytes.extend_from_slice(&LEASE_SECONDS.to_be_bytes());
        }
        bytes.push(255);
        bytes.resize(300, 0);
        Response {
            to: if broadcast { Ipv4Addr::BROADCAST } else { request.client_ip },
            bytes,
        }
    }
}

fn is_client_address(address: Ipv4Addr) -> bool {
    let [first, second, third, last] = address.octets();
    [first, second, third] == [192, 168, 55] && (2..=254).contains(&last)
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
    fn offers_distinct_leases_and_acks_selected_address() {
        let mut server = Server::new(Ipv4Addr::new(9, 9, 9, 9));
        let now = Instant::now();
        let offer = server.handle(&packet(1, 1, &[]), Ipv4Addr::UNSPECIFIED, now).unwrap();
        assert_eq!(offer.to, Ipv4Addr::BROADCAST);
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 20]);
        let offer = server.handle(&packet(1, 2, &[]), Ipv4Addr::UNSPECIFIED, now).unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 21]);
        let request = packet(3, 1, &[50, 4, 192, 168, 55, 20, 54, 4, 192, 168, 55, 1]);
        let ack = server.handle(&request, Ipv4Addr::UNSPECIFIED, now).unwrap();
        assert_eq!(&ack.bytes[240..243], &[53, 1, 5]);
        assert_eq!(&ack.bytes[16..20], &[192, 168, 55, 20]);
        assert!(ack.bytes.windows(6).any(|bytes| bytes == [6, 4, 9, 9, 9, 9]));
        let conflict = packet(3, 3, &[50, 4, 192, 168, 55, 20]);
        let nak = server.handle(&conflict, Ipv4Addr::UNSPECIFIED, now).unwrap();
        assert_eq!(nak.bytes[242], 6);
    }

    #[test]
    fn discards_other_servers_relays_and_truncated_options() {
        let mut server = Server::new(Ipv4Addr::new(1, 1, 1, 1));
        let now = Instant::now();
        let mut relay = packet(1, 1, &[]);
        relay[24] = 10;
        for invalid in [relay, packet(1, 1, &[54, 4, 192, 168, 55, 2]), packet(1, 1, &[50, 4, 192])] {
            assert!(server.handle(&invalid, Ipv4Addr::UNSPECIFIED, now).is_none());
        }
        assert!(server.leases.is_empty());
    }

    #[test]
    fn renews_existing_lease_and_reuses_expired_offer() {
        let mut server = Server::new(Ipv4Addr::new(1, 1, 1, 1));
        let now = Instant::now();
        server.handle(&packet(1, 1, &[]), Ipv4Addr::UNSPECIFIED, now).unwrap();
        let later = now + Duration::from_secs(61);
        let offer = server.handle(&packet(1, 2, &[]), Ipv4Addr::UNSPECIFIED, later).unwrap();
        assert_eq!(&offer.bytes[16..20], &[192, 168, 55, 20]);
        let mut renewal = packet(3, 2, &[]);
        renewal[12..16].copy_from_slice(&[192, 168, 55, 20]);
        let ip = Ipv4Addr::new(192, 168, 55, 20);
        assert!(server.handle(&renewal, Ipv4Addr::UNSPECIFIED, later).is_none());
        assert_eq!(server.handle(&renewal, ip, later).unwrap().to, ip);
    }
}
