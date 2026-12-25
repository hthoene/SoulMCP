//! Who takes the connections there are.

use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Connections from one address that may be there without having shown who they are.
const MOST_STRANGERS: usize = 8;
/// One of so many places is kept for addresses from which somebody has come in before.
const KEPT: usize = 8;
/// Such addresses that are remembered.
const MOST_KNOWN: usize = 256;

#[derive(Debug, Default)]
struct State {
    strangers: BTreeMap<IpAddr, usize>,
    /// The one that came in last stands at the end.
    known: VecDeque<IpAddr>,
}

/// The connections of strangers, and the addresses that are none.
#[derive(Debug)]
pub(crate) struct Places {
    most: usize,
    state: Mutex<State>,
}

/// A connection of somebody who has not shown who they are. It counts until this is dropped.
#[derive(Debug)]
pub(crate) struct Stranger {
    places: Arc<Places>,
    from: IpAddr,
}

/// The part of an address that stands for one customer: whoever has one of IPv6 has 2^64.
fn customer(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(address) if !address.is_loopback() => {
            Ipv6Addr::from_bits(address.to_bits() >> 64 << 64).into()
        }
        address => address,
    }
}

impl Places {
    pub(crate) fn new(most: usize) -> Arc<Self> {
        let state = Mutex::default();
        Arc::new(Self { most, state })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets a stranger in beside the connections there are, or not. `is_many` is for an address
    /// that stands for many, for which there is no limit of its own.
    pub(crate) fn enter(
        self: &Arc<Self>,
        from: IpAddr,
        is_many: bool,
        there: usize,
    ) -> Option<Stranger> {
        let from = customer(from);
        let mut state = self.state();
        let kept = if state.known.contains(&from) {
            0
        } else {
            self.most / KEPT
        };
        let count = state.strangers.get(&from).copied().unwrap_or_default();
        if there + kept >= self.most || !is_many && count >= MOST_STRANGERS {
            return None;
        }
        state.strangers.insert(from, count + 1);
        let places = Arc::clone(self);
        Some(Stranger { places, from })
    }
}

impl Stranger {
    /// They have shown who they are, so they are none any more.
    pub(crate) fn comes_in(self) {
        let known = &mut self.places.state().known;
        known.retain(|address| *address != self.from);
        if known.len() >= MOST_KNOWN {
            known.pop_front();
        }
        known.push_back(self.from);
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let mut state = self.places.state();
        if let Some(count) = state.strangers.get_mut(&self.from) {
            *count -= 1;
            if *count == 0 {
                state.strangers.remove(&self.from);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn an_address_has_few_places_for_strangers() {
        let places = Places::new(100);
        for (one, same, other) in [
            ("9.9.9.9", "9.9.9.9", "9.9.9.8"),
            ("2001:db8::1", "2001:db8::2:1", "2001:db8:0:1::1"),
        ] {
            let mut held: Vec<_> = (0..MOST_STRANGERS)
                .map(|_| places.enter(ip(one), false, 0).unwrap())
                .collect();
            assert!(places.enter(ip(same), false, 0).is_none(), "{same}");
            assert!(places.enter(ip(other), false, 0).is_some(), "{other}");
            assert!(places.enter(ip(same), true, 0).is_some(), "{same}");
            held.pop();
            assert!(places.enter(ip(same), false, 0).is_some(), "{same}");
        }
        assert!(places.state().strangers.is_empty());
    }

    #[test]
    fn the_last_places_are_for_known_addresses() {
        let (places, one) = (Places::new(32), ip("9.9.9.9"));
        assert!(places.enter(one, true, 27).is_some());
        assert!(places.enter(one, true, 28).is_none());
        places.enter(one, false, 0).unwrap().comes_in();
        assert!(places.enter(one, false, 31).is_some());
        assert!(places.enter(one, false, 32).is_none());
        assert!(places.enter(ip("9.9.9.8"), false, 28).is_none());
        for number in 0..1000 {
            let other = std::net::Ipv4Addr::from_bits(number).into();
            places.enter(other, false, 0).unwrap().comes_in();
        }
        assert_eq!(places.state().known.len(), MOST_KNOWN);
        assert!(places.state().strangers.is_empty());
    }
}
