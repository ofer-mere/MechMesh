//! Network addresses with the size of their network, such as `10.0.0.2/24`.
//!
//! The standard library of Rust knows addresses but not networks. The same texts are right here,
//! and they are shown in the same form, as with `ipaddress.ip_interface` of Python.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// An address of one network socket, and which addresses are in the same network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceAddress {
    /// The address alone. Two sockets with the same one cannot be told apart.
    pub address: IpAddr,
    /// How many bits at the start of the address name the network.
    pub prefix: u32,
    /// The text after `%` in an IPv6 address: the socket on which the address counts.
    zone: Option<String>,
}

/// The first address of a network, and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network(InterfaceAddress);

impl InterfaceAddress {
    /// Read an IPv4 or IPv6 address. Without a size, the network holds only this address.
    pub fn parse(text: &str) -> Option<InterfaceAddress> {
        let (address, size) = match text.split_once('/') {
            Some((address, size)) => (address, Some(size)),
            None => (text, None),
        };
        if let Ok(address) = address.parse::<Ipv4Addr>() {
            let prefix = size.map_or(Some(32), |s| length(s, 32).or_else(|| mask_length(s)))?;
            return Some(InterfaceAddress { address: address.into(), prefix, zone: None });
        }
        let (address, zone) = match address.split_once('%') {
            Some((_, zone)) if zone.is_empty() || zone.contains('%') => return None,
            Some((address, zone)) => (address, Some(zone.to_string())),
            None => (address, None),
        };
        let address = address.parse::<Ipv6Addr>().ok()?;
        let prefix = size.map_or(Some(128), |s| length(s, 128))?;
        Some(InterfaceAddress { address: address.into(), prefix, zone })
    }

    /// The network that this address belongs to.
    pub fn network(&self) -> Network {
        let first: IpAddr = match self.address {
            IpAddr::V4(a) => Ipv4Addr::from(u32::from(a) & u32::MAX.checked_shl(32 - self.prefix).unwrap_or(0)).into(),
            IpAddr::V6(a) => Ipv6Addr::from(u128::from(a) & u128::MAX.checked_shl(128 - self.prefix).unwrap_or(0)).into(),
        };
        // Python keeps the zone only if the address is the first one of its network. Both checkers must agree.
        let zone = if first == self.address { self.zone.clone() } else { None };
        Network(InterfaceAddress { address: first, prefix: self.prefix, zone })
    }
}

impl fmt::Display for InterfaceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.address)?;
        if let Some(zone) = &self.zone {
            write!(f, "%{zone}")?;
        }
        write!(f, "/{}", self.prefix)
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The size of a network as a number of bits: `24`.
fn length(text: &str, most: u32) -> Option<u32> {
    let is_number = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    text.parse::<u32>().ok().filter(|n| is_number && *n <= most)
}

/// The size of a network as a mask (`255.255.255.0`) or as the opposite of a mask (`0.0.0.255`).
fn mask_length(text: &str) -> Option<u32> {
    let bits = u32::from(text.parse::<Ipv4Addr>().ok()?);
    [bits, !bits].into_iter().find(|b| b.leading_ones() + b.trailing_zeros() >= 32).map(u32::leading_ones)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each answer was compared with `ipaddress.ip_interface` of Python 3.12.
    #[test]
    fn right_and_wrong_addresses() {
        for good in
            ["10.0.0.2", "10.0.0.2/24", "10.0.0.2/024", "10.0.0.2/255.255.255.0", "10.0.0.2/0.0.0.255", "10.0.0.2/0.0.0.0", "::ffff:1.2.3.4", "::1.2.3.4/64", "fe80::1%eth0.1"]
        {
            assert!(InterfaceAddress::parse(good).is_some(), "{good}");
        }
        for bad in ["10.0.0", "10.0.0.02", "10.0.0.2/", "10.0.0.2/33", "10.0.0.2/+4", "10.0.0.2/255.0.255.0", "10.0.0.2/24/8", "1.2.3.4%x", "::1.2.3.4/129", "fe80::1%", "a.b"] {
            assert!(InterfaceAddress::parse(bad).is_none(), "{bad}");
        }
    }

    /// The text of the address with its size, and of its network, as Python 3.12 prints them.
    #[test]
    fn how_addresses_and_networks_are_shown() {
        for (text, address, network) in [
            ("10.0.0.2", "10.0.0.2/32", "10.0.0.2/32"),
            ("10.0.0.2/24", "10.0.0.2/24", "10.0.0.0/24"),
            ("10.0.0.2/255.255.255.0", "10.0.0.2/24", "10.0.0.0/24"),
            ("10.0.0.2/0.0.0.255", "10.0.0.2/24", "10.0.0.0/24"),
            ("10.0.0.2/0.0.0.0", "10.0.0.2/0", "0.0.0.0/0"),
            ("10.0.0.2/255.255.255.255", "10.0.0.2/32", "10.0.0.2/32"),
            ("10.0.0.2/127.255.255.255", "10.0.0.2/1", "0.0.0.0/1"),
            ("::ffff:1.2.3.4", "::ffff:1.2.3.4/128", "::ffff:1.2.3.4/128"),
            ("::1.2.3.4/64", "::102:304/64", "::/64"),
            ("::1.2.3.4/0", "::102:304/0", "::/0"),
            ("1:0:0:2:0:0:0.0.0.0", "1:0:0:2::/128", "1:0:0:2::/128"),
            ("1:0:2:3:4:5:6.7.8.9", "1:0:2:3:4:5:607:809/128", "1:0:2:3:4:5:607:809/128"),
            ("fe80::1%eth0.1", "fe80::1%eth0.1/128", "fe80::1%eth0.1/128"),
            ("fe80::1%eth0.1/64", "fe80::1%eth0.1/64", "fe80::/64"),
        ] {
            let read = InterfaceAddress::parse(text).unwrap();
            assert_eq!((read.to_string().as_str(), read.network().to_string().as_str()), (address, network), "{text}");
        }
    }

    #[test]
    fn who_is_in_the_same_network() {
        let network = |text: &str| InterfaceAddress::parse(text).unwrap().network();
        assert_eq!(network("10.0.0.1/24"), network("10.0.0.200/255.255.255.0"));
        assert_ne!(network("10.0.0.1/24"), network("10.0.1.1/24"));
        assert_ne!(network("10.0.0.1/24"), network("10.0.0.1/16"));
        assert_ne!(network("0.0.0.1/0"), network("::0.0.0.1/0"));
        assert_eq!(network("fe80::1%a.b/64"), network("fe80::1%c.d/64"));
    }
}
