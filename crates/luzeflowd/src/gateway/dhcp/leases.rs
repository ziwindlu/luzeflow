use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::{is_client_address, Lan, Lease, Response, Server};
use crate::state::write_private;

// The largest pool has 253 entries. A full JSON snapshot fits well within this limit.
const MAX_FILE_BYTES: u64 = 64 * 1024;

impl<T> Lease<T> {
    fn with_expiry<U>(self, expires: U) -> Lease<U> {
        Lease {
            client: self.client,
            address: self.address,
            expires,
        }
    }
}

impl Server {
    #[cfg(test)]
    pub(in crate::gateway) fn persistent(dns: Ipv4Addr, path: PathBuf) -> io::Result<Self> {
        Self::with_lan(dns, path, Ipv4Addr::new(192, 168, 55, 1), Lan::default())
    }

    pub(in crate::gateway) fn with_lan(
        dns: Ipv4Addr,
        path: PathBuf,
        gateway: Ipv4Addr,
        lan: Lan,
    ) -> io::Result<Self> {
        let mut leases = load(&path, gateway)?;
        // Narrowing the pool must never re-offer an address outside its new bounds.
        leases.retain(|lease| (lan.pool_start..=lan.pool_end).contains(&lease.address.octets()[3]));
        Ok(Self {
            dns,
            leases,
            path,
            gateway,
            lan,
        })
    }

    pub(in crate::gateway) fn handle_durable(
        &mut self,
        packet: &[u8],
        source: Ipv4Addr,
        now: Instant,
    ) -> io::Result<Option<Response>> {
        let previous = self.leases.clone();
        let reply = self.handle(packet, source, now);
        if self.leases != previous {
            if let Err(error) = self.save(now) {
                self.leases = previous;
                return Err(error);
            }
        }
        Ok(reply)
    }

    fn save(&self, now: Instant) -> io::Result<()> {
        let wall_now = SystemTime::now();
        let saved: Vec<_> = self
            .leases
            .iter()
            .map(|lease| lease.with_expiry(wall_now + lease.expires.saturating_duration_since(now)))
            .collect();
        write_private(&self.path, &serde_json::to_vec(&saved)?)?;
        // Persist the directory entry from the atomic rename before replying.
        if let Some(directory) = self.path.parent() {
            File::open(directory)?.sync_all()?;
        }
        Ok(())
    }
}

fn load(path: &Path, gateway: Ipv4Addr) -> io::Result<Vec<Lease<Instant>>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid gateway DHCP leases");
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES => {
            return Err(invalid());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid());
    }
    let saved: Vec<Lease<SystemTime>> = serde_json::from_slice(&data)?;
    if saved.len() > 253 {
        return Err(invalid());
    }
    let now = Instant::now();
    let wall_now = SystemTime::now();
    let mut addresses = HashSet::new();
    let mut clients = HashSet::new();
    let mut leases = Vec::new();
    for lease in saved {
        if !is_client_address(gateway, lease.address)
            || !addresses.insert(lease.address)
            || lease
                .client
                .is_some_and(|mac| mac == [0; 6] || mac[0] & 1 != 0 || !clients.insert(mac))
        {
            return Err(invalid());
        }
        if let Ok(remaining) = lease.expires.duration_since(wall_now) {
            if remaining > Duration::from_secs(24 * 3600) {
                return Err(invalid());
            }
            leases.push(lease.with_expiry(now + remaining));
        }
    }
    Ok(leases)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discards_expired_leases_and_retains_declined_addresses() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("leases.json");
        let expired = Lease {
            client: Some([2, 0, 0, 0, 0, 1]),
            address: Ipv4Addr::new(192, 168, 55, 20),
            expires: SystemTime::UNIX_EPOCH,
        };
        let declined = Lease {
            client: None,
            address: Ipv4Addr::new(192, 168, 55, 21),
            expires: SystemTime::now() + Duration::from_secs(90),
        };
        write_private(&path, &serde_json::to_vec(&[expired, declined]).unwrap()).unwrap();
        let server = Server::persistent(Ipv4Addr::LOCALHOST, path).unwrap();
        let client = [2, 0, 0, 0, 0, 2];
        assert!(server.available(expired.address, client));
        assert!(!server.available(declined.address, client));
    }

    #[test]
    fn rejects_corrupt_oversized_or_conflicting_lease_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("leases.json");
        let lease = Lease {
            client: Some([2, 0, 0, 0, 0, 1]),
            address: Ipv4Addr::new(192, 168, 55, 20),
            expires: SystemTime::now() + Duration::from_secs(60),
        };
        for data in [
            b"{".to_vec(),
            vec![b' '; MAX_FILE_BYTES as usize + 1],
            serde_json::to_vec(&[
                lease,
                Lease {
                    client: None,
                    ..lease
                },
            ])
            .unwrap(),
            serde_json::to_vec(&[
                lease,
                Lease {
                    address: Ipv4Addr::new(192, 168, 55, 21),
                    ..lease
                },
            ])
            .unwrap(),
            serde_json::to_vec(&[Lease {
                address: Ipv4Addr::LOCALHOST,
                ..lease
            }])
            .unwrap(),
            serde_json::to_vec(&[Lease {
                client: Some([0; 6]),
                ..lease
            }])
            .unwrap(),
        ] {
            write_private(&path, &data).unwrap();
            assert!(Server::persistent(Ipv4Addr::LOCALHOST, path.clone()).is_err());
            assert_eq!(fs::read(&path).unwrap(), data);
        }
    }
}
