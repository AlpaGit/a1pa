//! The client's address behind a trusted proxy: the configured header (`CF-Connecting-IP`
//! behind Cloudflare) is believed only from the proxies' own addresses, so nobody reaching the
//! port directly can choose the address the per-address limits count. It is used for the limits
//! only.

use std::net::IpAddr;

/// An address range, `10.0.0.0/8` or `fc00::/7` (a bare address is a range of one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    prefix: u8,
}

impl Cidr {
    pub fn parse(text: &str) -> Option<Cidr> {
        let text = text.trim();
        let (addr, prefix) = match text.split_once('/') {
            Some((a, p)) => (a, Some(p.parse::<u8>().ok()?)),
            None => (text, None),
        };
        let net: IpAddr = addr.parse().ok()?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        let prefix = prefix.unwrap_or(max);
        (prefix <= max).then_some(Cidr { net, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        match (self.net, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                prefix_eq(&net.octets(), &ip.octets(), self.prefix)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                prefix_eq(&net.octets(), &ip.octets(), self.prefix)
            }
            _ => false,
        }
    }
}

fn prefix_eq(a: &[u8], b: &[u8], prefix: u8) -> bool {
    let full = usize::from(prefix / 8);
    if a[..full] != b[..full] {
        return false;
    }
    let rest = prefix % 8;
    rest == 0 || {
        let mask = 0xffu8 << (8 - rest);
        a[full] & mask == b[full] & mask
    }
}

/// Where a proxy in front of the relay usually connects from: loopback and private networks
/// (a local cloudflared, Caddy on the same host, a tunnel's host on the LAN).
pub fn private_ranges() -> Vec<Cidr> {
    [
        "127.0.0.0/8",
        "10.0.0.0/8",
        "172.16.0.0/12",
        "192.168.0.0/16",
        "100.64.0.0/10",
        "::1/128",
        "fc00::/7",
        "fe80::/10",
    ]
    .iter()
    .filter_map(|c| Cidr::parse(c))
    .collect()
}

/// The client's address: the header's (its last entry, the one the proxy itself added) when the
/// TCP peer is a trusted proxy and the value reads as an address, else the peer's own.
pub(crate) fn client_ip(header: Option<&str>, peer: IpAddr, trusted: &[Cidr]) -> IpAddr {
    if !trusted.iter().any(|c| c.contains(peer)) {
        return peer;
    }
    header
        .and_then(|v| v.rsplit(',').next())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn ranges_parse_and_contain() {
        let net = Cidr::parse("10.77.20.0/24").unwrap();
        assert!(net.contains(ip("10.77.20.18")));
        assert!(!net.contains(ip("10.77.21.1")));
        assert!(
            Cidr::parse("172.16.0.0/12")
                .unwrap()
                .contains(ip("172.31.255.1"))
        );
        assert!(
            !Cidr::parse("172.16.0.0/12")
                .unwrap()
                .contains(ip("172.32.0.1"))
        );
        assert!(Cidr::parse("fc00::/7").unwrap().contains(ip("fd12::1")));
        assert!(
            Cidr::parse("127.0.0.1")
                .unwrap()
                .contains(ip("::ffff:127.0.0.1"))
        );
        assert!(
            Cidr::parse("0.0.0.0/0")
                .unwrap()
                .contains(ip("203.0.113.9"))
        );
        assert!(Cidr::parse("10.0.0.0/33").is_none());
        assert!(Cidr::parse("nope").is_none());
    }

    #[test]
    fn the_header_is_believed_only_from_a_trusted_proxy() {
        let trusted = private_ranges();
        let tunnel = ip("10.77.20.1");
        let stranger = ip("203.0.113.50");
        assert_eq!(
            client_ip(Some("198.51.100.7"), tunnel, &trusted),
            ip("198.51.100.7")
        );
        assert_eq!(
            client_ip(Some("1.1.1.1, 198.51.100.7"), tunnel, &trusted),
            ip("198.51.100.7")
        );
        assert_eq!(client_ip(Some("garbage"), tunnel, &trusted), tunnel);
        assert_eq!(client_ip(None, tunnel, &trusted), tunnel);
        // Someone reaching the port directly does not choose the address that is counted.
        assert_eq!(
            client_ip(Some("198.51.100.7"), stranger, &trusted),
            stranger
        );
    }
}
