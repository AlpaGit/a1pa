//! Limits that protect the relay: connections at once (all, and per address) and new
//! connections per minute per address. One IPv6 /64 counts as one address: a single host
//! usually holds a whole /64. The two are taken apart: connections at once are counted before
//! the request is read (when the TCP peer is the client), the rate once the route is known (the
//! PC's own sockets, proven by their owner header, do not spend it).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::{Config, Lock as Mutex};

/// The key of an address for the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum IpKey {
    V4([u8; 4]),
    V6Net([u8; 8]),
}

pub(crate) fn ip_key(ip: IpAddr) -> IpKey {
    match ip {
        IpAddr::V4(v4) => IpKey::V4(v4.octets()),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpKey::V4(v4.octets()),
            None => {
                let mut net = [0u8; 8];
                net.copy_from_slice(&v6.octets()[..8]);
                IpKey::V6Net(net)
            }
        },
    }
}

/// Why a connection was turned away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    TooMany,
    TooFast,
}

struct PerIp {
    conns: usize,
    tokens: f64,
    refilled: Instant,
}

pub(crate) struct Limits {
    open: AtomicUsize,
    max_conns: usize,
    per_ip_max: usize,
    rate: f64,
    per_ip: Mutex<HashMap<IpKey, PerIp>>,
}

impl Limits {
    pub fn new(config: &Config) -> Limits {
        Limits {
            open: AtomicUsize::new(0),
            max_conns: config.max_conns,
            per_ip_max: config.max_conns_per_ip,
            rate: f64::from(config.conn_rate_per_ip.max(1)),
            per_ip: Mutex::new(HashMap::new()),
        }
    }

    /// A slot among all connections, held until dropped; `None` when the relay is full.
    pub fn open_slot(self: &Arc<Self>) -> Option<Slot> {
        let mut now = self.open.load(Ordering::Relaxed);
        loop {
            if now >= self.max_conns {
                return None;
            }
            match self
                .open
                .compare_exchange_weak(now, now + 1, Ordering::AcqRel, Ordering::Relaxed)
            {
                Ok(_) => return Some(Slot(self.clone())),
                Err(seen) => now = seen,
            }
        }
    }

    /// One more connection at once from `ip`, held until the guard drops.
    pub fn admit(self: &Arc<Self>, ip: IpAddr) -> Result<Admitted, Refusal> {
        let key = ip_key(ip);
        let mut map = self.per_ip.lock();
        let entry = self.entry(&mut map, key);
        if entry.conns >= self.per_ip_max {
            return Err(Refusal::TooMany);
        }
        entry.conns += 1;
        Ok(Admitted {
            limits: self.clone(),
            key,
        })
    }

    /// One more new connection from `ip` this minute.
    pub fn take_rate(&self, ip: IpAddr) -> Result<(), Refusal> {
        let mut map = self.per_ip.lock();
        let entry = self.entry(&mut map, ip_key(ip));
        if entry.tokens < 1.0 {
            return Err(Refusal::TooFast);
        }
        entry.tokens -= 1.0;
        Ok(())
    }

    /// The address's entry, its bucket refilled for the time gone by.
    fn entry<'a>(&self, map: &'a mut HashMap<IpKey, PerIp>, key: IpKey) -> &'a mut PerIp {
        let now = Instant::now();
        let entry = map.entry(key).or_insert(PerIp {
            conns: 0,
            tokens: self.rate,
            refilled: now,
        });
        let elapsed = now.duration_since(entry.refilled).as_secs_f64();
        entry.tokens = (entry.tokens + elapsed * self.rate / 60.0).min(self.rate);
        entry.refilled = now;
        entry
    }

    /// Forgets addresses with no connection whose bucket is full again.
    pub fn sweep(&self) {
        let now = Instant::now();
        let rate = self.rate;
        self.per_ip.lock().retain(|_, e| {
            let full = e.tokens + now.duration_since(e.refilled).as_secs_f64() * rate / 60.0;
            e.conns > 0 || full < rate
        });
    }

    #[cfg(test)]
    pub fn tracked(&self) -> usize {
        self.per_ip.lock().len()
    }
}

pub(crate) struct Slot(Arc<Limits>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) struct Admitted {
    limits: Arc<Limits>,
    key: IpKey,
}

impl Drop for Admitted {
    fn drop(&mut self) {
        if let Some(e) = self.limits.per_ip.lock().get_mut(&self.key) {
            e.conns = e.conns.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn limits(per_ip: usize, rate: u32) -> Arc<Limits> {
        Arc::new(Limits::new(&Config {
            max_conns: 3,
            max_conns_per_ip: per_ip,
            conn_rate_per_ip: rate,
            ..Config::default()
        }))
    }

    #[test]
    fn an_ipv6_slash_64_is_one_address() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:bbbb::9".parse().unwrap();
        let c: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        assert_ne!(ip_key(a), ip_key(c));
        let mapped = IpAddr::V6(Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped());
        assert_eq!(
            ip_key(mapped),
            ip_key(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)))
        );
        assert_ne!(ip_key(IpAddr::V6(Ipv6Addr::LOCALHOST)), ip_key(c));
    }

    #[test]
    fn connections_per_address_and_in_all_are_capped() {
        let l = limits(2, 1000);
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        let a = l.admit(ip).unwrap();
        let _b = l.admit(ip).unwrap();
        assert_eq!(l.admit(ip).err(), Some(Refusal::TooMany));
        drop(a);
        let _c = l.admit(ip).unwrap();
        assert!(l.admit("192.0.2.2".parse().unwrap()).is_ok());

        let s1 = l.open_slot().unwrap();
        let _s2 = l.open_slot().unwrap();
        let _s3 = l.open_slot().unwrap();
        assert!(l.open_slot().is_none());
        drop(s1);
        assert!(l.open_slot().is_some());
    }

    #[test]
    fn new_connections_per_minute_are_rate_limited_then_forgotten() {
        let l = limits(100, 3);
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        for _ in 0..3 {
            l.take_rate(ip).unwrap();
        }
        assert_eq!(l.take_rate(ip).err(), Some(Refusal::TooFast));
        assert!(l.take_rate("192.0.2.2".parse().unwrap()).is_ok());
        assert_eq!(l.tracked(), 2);
        drop(l.admit("192.0.2.2".parse().unwrap()).unwrap());
        l.sweep();
        assert_eq!(l.tracked(), 2, "their buckets are not full again yet");
    }
}
