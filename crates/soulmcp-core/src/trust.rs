//! Players who let an agent build on their behalf. Only here, in memory: it ends with their visit.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a player has to say that they mean it.
pub const OFFERED: Duration = Duration::from_mins(1);

/// A player in the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The UUID.
    pub id: u128,
    /// The name.
    pub name: String,
}

/// What a player was told before they say yes.
#[derive(Debug)]
struct Offer {
    key: String,
    code: String,
    until: Instant,
}

#[derive(Debug, Default)]
struct Inner {
    /// The id of a key, and who trusts it.
    given: Vec<(String, Person)>,
    /// One for each player.
    offers: BTreeMap<u128, Offer>,
}

/// Who trusts which key.
#[derive(Debug, Default)]
pub struct Trusts(Mutex<Inner>);

impl Trusts {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes what a player was told, with a code that only they have read. A sign they click or a
    /// command run in their name does not know it.
    pub fn offer(&self, key: &str, player: u128, code: String, now: Instant) {
        let mut inner = self.inner();
        inner.offers.retain(|_, offer| now < offer.until);
        let (key, until) = (key.to_owned(), now + OFFERED);
        inner.offers.insert(player, Offer { key, code, until });
    }

    /// Lets a key build on behalf of a player who answers with their code. Each counts once, and a
    /// wrong one ends it, too.
    pub fn accept(&self, key: &str, person: Person, code: &str, now: Instant) -> bool {
        let mut inner = self.inner();
        let offer = inner.offers.remove(&person.id);
        let is_it = |offer: &Offer| offer.key == key && offer.code == code && now < offer.until;
        let counts = offer.as_ref().is_some_and(is_it);
        if counts {
            inner
                .given
                .retain(|(own, who)| own != key || who.id != person.id);
            inner.given.push((key.to_owned(), person));
        }
        counts
    }

    /// The player with this name, in any case, if they trust the key.
    pub fn find(&self, key: &str, name: &str) -> Option<Person> {
        let inner = self.inner();
        let mut own = inner.given.iter().filter(|(own, _)| own == key);
        let found = own.find(|(_, who)| who.name.eq_ignore_ascii_case(name));
        found.map(|(_, who)| who.clone())
    }

    /// Whether a player trusts a key.
    pub fn holds(&self, key: &str, player: u128) -> bool {
        let inner = self.inner();
        let mut given = inner.given.iter();
        given.any(|(own, who)| own == key && who.id == player)
    }

    /// The ids of all trusted keys, each with who trusts it.
    pub fn all(&self) -> Vec<(String, Person)> {
        self.inner().given.clone()
    }

    /// Ends the trust of a player in a key, or that of all, and answers whose it was.
    pub fn end(&self, key: &str, player: Option<u128>) -> Vec<Person> {
        let is_it = |who: u128| player.is_none_or(|player| player == who);
        let mut inner = self.inner();
        inner
            .offers
            .retain(|who, offer| offer.key != key || !is_it(*who));
        let gone = |(own, who): &mut (String, Person)| own == key && is_it(who.id);
        inner
            .given
            .extract_if(.., gone)
            .map(|(_, who)| who)
            .collect()
    }

    /// Ends all trust of a player who has left, and answers in which keys.
    pub fn left(&self, player: u128) -> Vec<(String, Person)> {
        let mut inner = self.inner();
        inner.offers.remove(&player);
        let gone = |(_, who): &mut (String, Person)| who.id == player;
        inner.given.extract_if(.., gone).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: u128, name: &str) -> Person {
        let name = name.to_owned();
        Person { id, name }
    }

    #[test]
    fn only_the_player_who_has_read_the_code_can_trust_a_key() {
        let (trusts, now) = (Trusts::default(), Instant::now());
        let (anna, bob) = (person(1, "Anna"), person(2, "Bob"));
        let offer = || trusts.offer("k", 1, "abc".to_owned(), now);
        assert!(!trusts.accept("k", anna.clone(), "abc", now));
        offer();
        // Another player, another key, a wrong code, and too late.
        assert!(!trusts.accept("k", bob, "abc", now));
        assert!(!trusts.accept("other", anna.clone(), "abc", now));
        assert!(!trusts.accept("k", anna.clone(), "abc", now));
        offer();
        assert!(!trusts.accept("k", anna.clone(), "", now));
        offer();
        assert!(!trusts.accept("k", anna.clone(), "abc", now + OFFERED));
        assert_eq!(trusts.all().len(), 0);
        offer();
        assert!(trusts.accept("k", anna.clone(), "abc", now));
        assert_eq!(trusts.find("k", "anna"), Some(anna.clone()));
        assert!(trusts.find("other", "Anna").is_none() && trusts.holds("k", 1));
        // A code counts once.
        trusts.end("k", Some(1));
        assert!(!trusts.accept("k", anna, "abc", now) && !trusts.holds("k", 1));
    }

    #[test]
    fn it_ends_with_the_visit_or_for_a_single_key() {
        let (trusts, now) = (Trusts::default(), Instant::now());
        for key in ["a", "b"] {
            for (id, name) in [(1, "Anna"), (2, "Bob")] {
                trusts.offer(key, id, "x".to_owned(), now);
                assert!(trusts.accept(key, person(id, name), "x", now));
            }
        }
        assert_eq!(trusts.left(1).len(), 2);
        assert_eq!(trusts.end("a", None), [person(2, "Bob")]);
        assert_eq!(trusts.all(), [("b".to_owned(), person(2, "Bob"))]);
    }
}
