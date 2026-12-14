//! Network endpoint identity (hostname, IP, …).
//!
//! Currently string-backed only; structured IP variants can be added later
//! without changing call sites that take [`NetworkAddress`].

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::net::{IpAddr, Ipv6Addr};
use std::str::FromStr;

const NTP_CLOUDFLARE: &str = "time.cloudflare.com";

/// Network endpoint identity (hostname, IP, …).
///
/// Currently string-backed only; structured IP variants can be added later
/// without changing call sites that take `&NetworkAddress`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NetworkAddress(String);

impl NetworkAddress {
    /// Cloudflare NTP hostname used as Cadmus's built-in time-sync server.
    pub fn ntp_cloudflare() -> Self {
        Self(NTP_CLOUDFLARE.to_string())
    }

    /// Returns the address as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn strip_trailing_ntp_port(s: &str) -> &str {
    if let Some(stripped) = s.strip_prefix('[').and_then(|rest| {
        rest.rsplit_once("]:")
            .filter(|(_, port)| *port == "123")
            .map(|(addr, _)| addr)
    }) {
        return stripped;
    }

    if let Some((host, port)) = s.rsplit_once(':')
        && port == "123"
        && (!host.contains(':') || host.parse::<IpAddr>().is_ok() || is_scoped_ipv6(host))
    {
        return host;
    }

    s
}

impl AsRef<str> for NetworkAddress {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for NetworkAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Error returned when a string cannot be parsed as a [`NetworkAddress`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkAddressParseError;

impl fmt::Display for NetworkAddressParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("network address must be a non-empty hostname or IP")
    }
}

impl std::error::Error for NetworkAddressParseError {}

impl FromStr for NetworkAddress {
    type Err = NetworkAddressParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(NetworkAddressParseError);
        }
        let host = strip_trailing_ntp_port(trimmed);
        if host.parse::<IpAddr>().is_ok() || is_scoped_ipv6(host) || is_hostname(host) {
            return Ok(Self(host.to_string()));
        }
        Err(NetworkAddressParseError)
    }
}

fn is_hostname(host: &str) -> bool {
    let host = match host.strip_suffix('.') {
        Some(stripped) => stripped,
        None => host,
    };
    if host.is_empty() || host.len() > 253 || !host.is_ascii() {
        return false;
    }
    host.split('.').all(is_hostname_label)
}

fn is_hostname_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 {
        return false;
    }
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
}

/// IPv6 literal with a zone index, such as `fe80::1%wlan0` or `fe80::1%2`.
fn is_scoped_ipv6(host: &str) -> bool {
    let Some((addr, zone)) = host.split_once('%') else {
        return false;
    };
    addr.parse::<Ipv6Addr>().is_ok()
        && !zone.is_empty()
        && zone
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'))
}

impl Serialize for NetworkAddress {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for NetworkAddress {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hostname() {
        let addr: NetworkAddress = "time.cloudflare.com".parse().unwrap();
        assert_eq!(addr.as_str(), "time.cloudflare.com");
    }

    #[test]
    fn parses_hostname_with_underscore_label() {
        let addr: NetworkAddress = "ntp_box.lan".parse().unwrap();
        assert_eq!(addr.as_str(), "ntp_box.lan");
    }

    #[test]
    fn parses_string_ip() {
        let addr: NetworkAddress = "192.168.1.1".parse().unwrap();
        assert_eq!(addr.as_str(), "192.168.1.1");
    }

    #[test]
    fn trims_whitespace() {
        let addr: NetworkAddress = "  pool.ntp.org  ".parse().unwrap();
        assert_eq!(addr.as_str(), "pool.ntp.org");
    }

    #[test]
    fn rejects_empty() {
        assert!("".parse::<NetworkAddress>().is_err());
        assert!("   ".parse::<NetworkAddress>().is_err());
    }

    #[test]
    fn ntp_cloudflare_host() {
        assert_eq!(
            NetworkAddress::ntp_cloudflare().as_str(),
            "time.cloudflare.com"
        );
    }

    #[test]
    fn serde_roundtrip() {
        let addr = NetworkAddress::ntp_cloudflare();
        let json = serde_json::to_string(&addr).unwrap();
        assert_eq!(json, "\"time.cloudflare.com\"");
        let back: NetworkAddress = serde_json::from_str(&json).unwrap();
        assert_eq!(back, addr);
    }

    #[test]
    fn serde_rejects_empty() {
        assert!(serde_json::from_str::<NetworkAddress>("\"\"").is_err());
    }

    #[test]
    fn strips_trailing_ntp_port_from_ipv4() {
        let addr: NetworkAddress = "192.168.0.1:123".parse().unwrap();
        assert_eq!(addr.as_str(), "192.168.0.1");
    }

    #[test]
    fn strips_trailing_ntp_port_from_hostname() {
        let addr: NetworkAddress = "pool.ntp.org:123".parse().unwrap();
        assert_eq!(addr.as_str(), "pool.ntp.org");
    }

    #[test]
    fn strips_trailing_ntp_port_from_unbracketed_ipv6() {
        let addr: NetworkAddress = "2001:db8::1:123".parse().unwrap();
        assert_eq!(addr.as_str(), "2001:db8::1");
    }

    #[test]
    fn strips_trailing_ntp_port_from_bracketed_ipv6() {
        let addr: NetworkAddress = "[2001:db8::1]:123".parse().unwrap();
        assert_eq!(addr.as_str(), "2001:db8::1");
    }

    #[test]
    fn leaves_address_without_ntp_port_unchanged() {
        let cases = ["time.cloudflare.com", "192.168.0.1", "2001:db8::1"];
        for input in cases {
            let addr: NetworkAddress = input.parse().unwrap();
            assert_eq!(addr.as_str(), input, "input: {input}");
        }
    }

    #[test]
    fn accepts_fqdn_trailing_dot() {
        let addr: NetworkAddress = "pool.ntp.org.".parse().unwrap();
        assert_eq!(addr.as_str(), "pool.ntp.org.");
    }

    #[test]
    fn rejects_repeated_trailing_dots() {
        assert!("pool.ntp.org..".parse::<NetworkAddress>().is_err());
    }

    #[test]
    fn rejects_garbage() {
        let cases = [
            "!!!",
            "not a host",
            "time..cloudflare.com",
            "-bad.example",
            "bad-.example",
            "pool.ntp.org:456",
        ];
        for input in cases {
            assert!(input.parse::<NetworkAddress>().is_err(), "input: {input}");
        }
    }

    #[test]
    fn accepts_scoped_link_local_ipv6() {
        let cases = ["fe80::1%wlan0", "fe80::1%2"];
        for input in cases {
            let addr: NetworkAddress = input.parse().unwrap();
            assert_eq!(addr.as_str(), input, "input: {input}");
        }
    }

    #[test]
    fn strips_trailing_ntp_port_from_scoped_ipv6() {
        let addr: NetworkAddress = "fe80::1%wlan0:123".parse().unwrap();
        assert_eq!(addr.as_str(), "fe80::1%wlan0");
    }

    #[test]
    fn rejects_zone_without_valid_ipv6() {
        let cases = [
            "fe80::1%",
            "fe80::zz%wlan0",
            "fe80::1%wlan 0",
            "time.cloudflare.com%eth0",
        ];
        for input in cases {
            assert!(input.parse::<NetworkAddress>().is_err(), "input: {input}");
        }
    }
}
