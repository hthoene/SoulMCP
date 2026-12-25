//! Addresses an agent may come from.

use std::fmt::{self, Display};
use std::net::IpAddr;

/// An address, or all that begin the same way: `10.0.0.5`, `10.0.0.0/8`, `fd00::/8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Net {
    address: IpAddr,
    /// How many bits count, of 128.
    bits: u8,
}

/// All addresses as those of IPv6, so that there is one kind.
fn number(address: IpAddr) -> u128 {
    let address = match address {
        IpAddr::V4(address) => address.to_ipv6_mapped(),
        IpAddr::V6(address) => address,
    };
    address.to_bits()
}

const fn most_bits(address: IpAddr) -> u8 {
    if address.is_ipv4() { 32 } else { 128 }
}

impl Net {
    /// Reads one; `None` if it is none.
    pub fn parse(text: &str) -> Option<Self> {
        let (address, bits) = text.split_once('/').unwrap_or((text, ""));
        let address: IpAddr = address.parse().ok()?;
        let most = most_bits(address);
        let bits = if text.contains('/') {
            bits.parse().ok().filter(|bits| *bits <= most)?
        } else {
            most
        };
        let bits = bits + (128 - most);
        Some(Self { address, bits })
    }

    /// Whether an address is one of them.
    pub fn contains(&self, address: IpAddr) -> bool {
        let differ = number(self.address) ^ number(address.to_canonical());
        // A shift by all bits is none.
        let rest = differ.checked_shr(128 - u32::from(self.bits));
        rest.is_none_or(|rest| rest == 0)
    }
}

impl Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let most = most_bits(self.address);
        let bits = self.bits - (128 - most);
        write!(f, "{}", self.address)?;
        if bits < most {
            write!(f, "/{bits}")?;
        }
        Ok(())
    }
}

/// The part of an address that stands for one customer: whoever has one of IPv6 has 2^64.
pub fn customer(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let part = address.to_bits() >> 64 << 64;
            std::net::Ipv6Addr::from_bits(part).into()
        }
        address @ IpAddr::V4(_) => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_net_holds_what_begins_the_same_way() {
        let cases = [
            ("10.0.0.5", "10.0.0.5", true),
            ("10.0.0.5", "10.0.0.6", false),
            ("10.0.0.0/8", "10.9.9.9", true),
            ("10.0.0.0/8", "11.0.0.0", false),
            ("10.0.0.0/8", "::ffff:10.1.1.1", true),
            ("0.0.0.0/0", "8.8.8.8", true),
            ("0.0.0.0/0", "2001:db8::1", false),
            ("::/0", "2001:db8::1", true),
            ("fd00::/8", "fd12::1", true),
            ("fd00::/8", "fe80::1", false),
        ];
        for (net, address, expected) in cases {
            let read = Net::parse(net).unwrap();
            assert_eq!(read.to_string(), net);
            assert_eq!(
                read.contains(address.parse().unwrap()),
                expected,
                "{net} {address}"
            );
        }
        for wrong in [
            "",
            "10.0.0",
            "10.0.0.0/33",
            "10.0.0.0/",
            "a/8",
            "10.0.0.0/8/8",
        ] {
            assert_eq!(Net::parse(wrong), None, "{wrong}");
        }
    }
}
