//! Who has tried wrong keys, and how often.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::net::customer;

const MINUTE: Duration = Duration::from_secs(60);
/// How long an address is shut out.
const SHUT_OUT: Duration = Duration::from_secs(600);
/// Addresses that are remembered. Whoever has more of them does not get more memory.
const MOST: usize = 4096;

#[derive(Clone, Copy, Debug)]
struct Tries {
    count: u32,
    since: Instant,
    shut_out: bool,
}

impl Tries {
    fn is_over(&self, now: Instant) -> bool {
        let time = if self.shut_out { SHUT_OUT } else { MINUTE };
        now.duration_since(self.since) >= time
    }
}

/// Counts wrong keys for each address.
#[derive(Debug, Default)]
pub struct Guard(Mutex<BTreeMap<IpAddr, Tries>>);

impl Guard {
    fn tries(&self) -> MutexGuard<'_, BTreeMap<IpAddr, Tries>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long an address still has to wait; `None` if it may try.
    pub fn shut_out(&self, address: IpAddr, now: Instant) -> Option<Duration> {
        let tries = self.tries();
        let tries = tries.get(&customer(address))?;
        let is_out = tries.shut_out && !tries.is_over(now);
        is_out.then(|| SHUT_OUT.saturating_sub(now.duration_since(tries.since)))
    }

    /// Counts a wrong key and answers how many there were within a minute. After `most` the
    /// address is shut out, unless it is one of this machine: there it would hit the agents of
    /// the owner, and whoever is on the machine has other ways.
    pub fn wrong(&self, address: IpAddr, most: u32, now: Instant) -> u32 {
        let mut all = self.tries();
        if all.len() >= MOST {
            all.retain(|_, tries| !tries.is_over(now));
        }
        let address = customer(address);
        if all.len() >= MOST && !all.contains_key(&address) {
            return most;
        }
        let new = Tries {
            count: 0,
            since: now,
            shut_out: false,
        };
        let tries = all.entry(address).or_insert(new);
        if tries.is_over(now) {
            *tries = new;
        }
        tries.count = tries.count.saturating_add(1);
        if tries.count >= most && !address.is_loopback() && !tries.shut_out {
            tries.shut_out = true;
            tries.since = now;
        }
        tries.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_shut_out_for_a_while() {
        let (guard, start) = (Guard::default(), Instant::now());
        let (one, other): (IpAddr, IpAddr) =
            ("9.9.9.9".parse().unwrap(), "8.8.8.8".parse().unwrap());
        for _ in 0..9 {
            guard.wrong(one, 10, start);
        }
        assert_eq!(guard.shut_out(one, start), None);
        guard.wrong(one, 10, start);
        assert_eq!(guard.shut_out(one, start), Some(SHUT_OUT));
        assert_eq!(guard.shut_out(other, start), None);
        assert_eq!(guard.shut_out(one, start + SHUT_OUT), None);
        // From then on it counts anew.
        assert_eq!(guard.wrong(one, 10, start + SHUT_OUT), 1);

        let (this, near): (IpAddr, IpAddr) = (
            "2001:db8::1".parse().unwrap(),
            "2001:db8::2".parse().unwrap(),
        );
        assert_eq!(
            (0..10).map(|_| guard.wrong(this, 10, start)).max(),
            Some(10)
        );
        assert!(guard.shut_out(near, start).is_some());
        let own: IpAddr = "127.0.0.1".parse().unwrap();
        assert_eq!((0..20).map(|_| guard.wrong(own, 10, start)).max(), Some(20));
        assert_eq!(guard.shut_out(own, start), None);
    }

    #[test]
    fn many_addresses_do_not_fill_the_memory() {
        let (guard, start) = (Guard::default(), Instant::now());
        for number in 0..10_000_u32 {
            guard.wrong(std::net::Ipv4Addr::from_bits(number).into(), 10, start);
        }
        assert_eq!(guard.tries().len(), MOST);
        guard.wrong("9.9.9.9".parse().unwrap(), 10, start + MINUTE);
        assert_eq!(guard.tries().len(), 1);
    }
}
