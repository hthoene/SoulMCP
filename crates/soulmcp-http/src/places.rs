//! Who takes the connections there are.

use std::collections::{BTreeMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One of so many places is kept for addresses from which somebody has come in before.
const KEPT: usize = 8;
/// Such addresses that are remembered.
const MOST_KNOWN: usize = 256;
const SECOND: Duration = Duration::from_secs(1);

/// The connection of somebody who has not shown who they are.
#[derive(Debug)]
struct Line {
    number: u64,
    from: IpAddr,
}

#[derive(Debug, Default)]
struct State {
    /// The oldest first.
    strangers: Vec<Line>,
    /// The one that came in last stands at the end.
    known: VecDeque<IpAddr>,
    /// Handshakes of each customer since that moment, for a second.
    handshakes: Option<(Instant, BTreeMap<IpAddr, u32>)>,
}

/// The connections of strangers, and the addresses that are none.
#[derive(Debug)]
pub(crate) struct Places {
    most: usize,
    /// Strangers at one address.
    strangers: usize,
    state: Mutex<State>,
}

/// A connection of somebody who has not shown who they are. It counts until this is dropped, or
/// until it was cut for another one.
#[derive(Debug)]
pub(crate) struct Stranger {
    places: Arc<Places>,
    number: u64,
    from: IpAddr,
}

/// The network an address is in, by its first bits; one of IPv4 stands for itself.
fn network(address: IpAddr, bits: u32) -> IpAddr {
    match address {
        IpAddr::V6(address) if !address.is_loopback() => {
            let rest = 128 - bits;
            Ipv6Addr::from_bits(address.to_bits() >> rest << rest).into()
        }
        address => address,
    }
}

/// The part of an address that stands for one machine or home: whoever has one of IPv6 has 2^64.
fn home(address: IpAddr) -> IpAddr {
    network(address, 64)
}

/// The part that stands for one customer, who often gets 256 such networks.
fn customer(address: IpAddr) -> IpAddr {
    network(address, 56)
}

impl State {
    /// The oldest line of a network, if there are `most` in it.
    fn oldest(&self, most: usize, is_in: impl Fn(IpAddr) -> bool) -> Option<u64> {
        let mut lines = self.strangers.iter().filter(|line| is_in(line.from));
        let oldest = lines.next()?.number;
        (lines.count() + 1 >= most).then_some(oldest)
    }

    /// Who gives way if there is no place left: the oldest line of the customer with the most of
    /// them, so that many lines of one never cut the single one of another. For a stranger nobody
    /// from a known address does.
    fn gives_way(&self, is_known: bool) -> Option<u64> {
        let lines = self.strangers.iter();
        let lines = lines.filter(|line| is_known || !self.known.contains(&line.from));
        let mut customers = BTreeMap::<IpAddr, (usize, u64)>::new();
        for line in lines {
            let (count, _) = customers
                .entry(customer(line.from))
                .or_insert((0, line.number));
            *count += 1;
        }
        let most = customers
            .into_values()
            .max_by_key(|(count, oldest)| (*count, std::cmp::Reverse(*oldest)));
        most.map(|(_, oldest)| oldest)
    }
}

impl Places {
    pub(crate) fn new(most: usize, strangers: usize) -> Arc<Self> {
        let state = Mutex::default();
        Arc::new(Self {
            most,
            strangers,
            state,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a line may cost us a handshake: `most` a second for a customer, 0 for any number.
    /// Known addresses have no limit, or a stranger beside the owner could use it up.
    pub(crate) fn may_shake_hands(&self, from: IpAddr, most: u32, now: Instant) -> bool {
        let mut state = self.state();
        if most == 0 || state.known.contains(&home(from)) {
            return true;
        }
        let is_over = |(since, _): &(Instant, _)| now.saturating_duration_since(*since) >= SECOND;
        if state.handshakes.as_ref().is_none_or(is_over) {
            state.handshakes = Some((now, BTreeMap::new()));
        }
        let count = state.handshakes.as_mut().map(|(_, all)| all);
        let count = count.map(|all| all.entry(customer(from)).or_default());
        count.is_some_and(|count| {
            *count = count.saturating_add(1);
            *count <= most
        })
    }

    /// Lets a stranger in beside the connections there are, and answers which one has to be cut for
    /// that: an agent shows its key at once, and whoever is slow loses their place. `None` if there
    /// is no place and nobody to cut. `is_many` is for an address that stands for many, for which
    /// there is no limit of its own.
    pub(crate) fn enter(
        self: &Arc<Self>,
        number: u64,
        from: IpAddr,
        is_many: bool,
        there: usize,
    ) -> Option<(Stranger, Option<u64>)> {
        let from = home(from);
        let mut state = self.state();
        let is_known = state.known.contains(&from);
        let own = || {
            let wide = customer(from);
            let near = state.oldest(self.strangers, |other| other == from);
            near.or_else(|| state.oldest(2 * self.strangers, |other| customer(other) == wide))
        };
        let mut cut = if is_many { None } else { own() };
        let kept = if is_known { 0 } else { self.most / KEPT };
        if cut.is_none() && there + kept >= self.most {
            cut = Some(state.gives_way(is_known)?);
        }
        state.strangers.retain(|line| Some(line.number) != cut);
        state.strangers.push(Line { number, from });
        let places = Arc::clone(self);
        let stranger = Stranger {
            places,
            number,
            from,
        };
        Some((stranger, cut))
    }
}

impl Stranger {
    /// They have shown who they are, so they are none any more. Not if their line was cut before:
    /// then nothing of what they ask for may happen, since they would not hear of it.
    pub(crate) fn comes_in(self) -> bool {
        let mut state = self.places.state();
        let is_there = state
            .strangers
            .iter()
            .any(|line| line.number == self.number);
        if is_there {
            state.known.retain(|address| *address != self.from);
            if state.known.len() >= MOST_KNOWN {
                state.known.pop_front();
            }
            state.known.push_back(self.from);
        }
        is_there
    }
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let mut state = self.places.state();
        state.strangers.retain(|line| line.number != self.number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_new_line_cuts_the_oldest_stranger_of_its_address() {
        let places = Places::new(100, 8);
        for (one, same, other) in [
            ("9.9.9.9", "9.9.9.9", "9.9.9.8"),
            ("2001:db8::1", "2001:db8::2:1", "2001:db8:0:1::1"),
        ] {
            let enter = |number, from, is_many| places.enter(number, ip(from), is_many, 0).unwrap();
            let mut held: Vec<_> = (0..8).map(|number| enter(number, one, false)).collect();
            assert!(held.iter().all(|(_, cut)| cut.is_none()));
            assert_eq!(enter(8, other, false).1, None, "{other}");
            assert_eq!(enter(9, same, true).1, None, "{same}");
            let (new, cut) = enter(10, same, false);
            assert_eq!(cut, Some(0), "{same}");
            // Whoever was cut does not come in any more, and the others do.
            assert!(!held.remove(0).0.comes_in());
            assert!(new.comes_in());
            assert_eq!(enter(11, same, false).1, None, "{same}");
        }
        assert!(places.state().strangers.is_empty());
    }

    #[test]
    fn a_customer_does_not_take_all_places_with_many_networks() {
        let places = Places::new(100, 8);
        let mut held = Vec::new();
        for number in 0..40 {
            let from = ip(&format!("2001:db8:0:1{:02x}::1", number % 4));
            held.push(places.enter(number, from, false, 0).unwrap());
            assert!(places.state().strangers.len() <= 16);
        }
        let other = places.enter(99, ip("2001:db8:0:200::1"), false, 0);
        assert_eq!(other.unwrap().1, None);
    }

    #[test]
    fn nobody_is_locked_out_by_strangers() {
        let (places, agent) = (Places::new(32, 8), ip("8.8.8.8"));
        let there = || places.state().strangers.len();
        // Somebody slow from far away, and one with many addresses.
        let mut held = vec![places.enter(0, ip("7.7.7.7"), false, 0).unwrap()];
        for number in 1..100 {
            let from = ip(&format!("9.9.9.{}", number % 5));
            held.push(places.enter(number, from, false, there()).unwrap());
        }
        assert_eq!(there(), 28);
        let (new, cut) = places.enter(100, agent, false, there()).unwrap();
        assert!(cut.is_some_and(|cut| cut != 0));
        assert!(new.comes_in());
        assert!(held.swap_remove(0).0.comes_in());
        // Known by now, so there are more places.
        let (_known, cut) = places.enter(101, agent, false, 28).unwrap();
        assert_eq!(cut, None);
        // Those who are let in are never cut, nor a known address for a stranger.
        drop(held);
        assert!(places.enter(102, ip("9.9.9.9"), false, 31).is_none());
        assert_eq!(places.enter(103, agent, false, 32).unwrap().1, Some(101));
    }

    #[test]
    fn only_the_last_addresses_are_known() {
        let places = Places::new(32, 8);
        for number in 0..1000 {
            let other = std::net::Ipv4Addr::from_bits(number).into();
            let (stranger, _) = places.enter(number.into(), other, false, 0).unwrap();
            assert!(stranger.comes_in());
        }
        assert_eq!(places.state().known.len(), MOST_KNOWN);
        assert!(places.state().strangers.is_empty());
    }

    #[test]
    fn strangers_have_few_handshakes_a_second() {
        let (places, now) = (Places::new(32, 8), Instant::now());
        let shakes = |from: &str, most, now| places.may_shake_hands(ip(from), most, now);
        assert_eq!((0..100).filter(|_| shakes("9.9.9.9", 20, now)).count(), 20);
        assert!(shakes("9.9.9.8", 20, now) && shakes("9.9.9.9", 0, now));
        assert!(shakes("9.9.9.9", 20, now + SECOND));
        let near = |number| format!("2001:db8:0:1{:02x}::1", number % 4);
        assert_eq!(
            (0..100)
                .filter(|n| shakes(&near(*n), 20, now + SECOND))
                .count(),
            20
        );
        let (owner, _) = places.enter(1, ip("9.9.9.9"), false, 0).unwrap();
        assert!(owner.comes_in());
        assert!((0..100).all(|_| shakes("9.9.9.9", 20, now + SECOND)));
    }
}
