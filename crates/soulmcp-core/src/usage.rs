//! What a key has used of its limits, and what is known of its agent.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::key::{Listing, OwnLimits};
use crate::settings::Limits;

/// How long an agent counts as one that has read text of strangers.
const FOREIGN: Duration = Duration::from_mins(30);
/// How long an agent that says nothing counts as connected.
const CONNECTED: Duration = Duration::from_hours(1);
/// Programs with one key whose lists are remembered.
const MOST_PROGRAMS: usize = 16;
/// Pictures right after each other.
const PICTURES_IN_A_ROW: u32 = 5;

/// So many a minute, with some right after each other.
#[derive(Clone, Copy, Debug, Default)]
struct Bucket {
    /// How many are free, at the time.
    state: Option<(f64, Instant)>,
}

impl Bucket {
    /// Takes one, or answers how long it takes until there is one. 0 a minute means no limit.
    fn take(&mut self, a_minute: u32, in_a_row: u32, now: Instant) -> Result<(), Duration> {
        if a_minute == 0 {
            return Ok(());
        }
        let (a_second, most) = (f64::from(a_minute) / 60.0, f64::from(in_a_row.max(1)));
        let free = self.state.map_or(most, |(free, at)| {
            let since = now.saturating_duration_since(at).as_secs_f64();
            (free + since * a_second).min(most)
        });
        if free < 1.0 {
            self.state = Some((free, now));
            return Err(Duration::from_secs_f64((1.0 - free) / a_second));
        }
        self.state = Some((free - 1.0, now));
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Used {
    calls: Bucket,
    pictures: Bucket,
    at_once: u32,
    listening: u32,
    foreign: Option<Instant>,
    /// Functions a person has agreed to for a while.
    always: BTreeMap<String, Instant>,
    seen: Option<Seen>,
    client: Option<String>,
    /// How each program sees its functions.
    lists: BTreeMap<String, List>,
}

/// What a program was told.
#[derive(Clone, Copy, Debug)]
struct List {
    is_short: bool,
    /// What the key and the settings said then.
    by: (Listing, usize),
    /// When it was here last.
    at: Instant,
}

/// The name of a program as far as it is kept.
fn cut(client: &str) -> String {
    client.chars().take(80).collect()
}

/// When and from where a key was used last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// Seconds since 1970.
    pub at: u64,
    /// The address.
    pub from: IpAddr,
}

/// Why a call has to wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Full {
    /// Too many a minute: again after this time.
    Calls(Duration),
    /// So many run already.
    AtOnce(u32),
    /// So many jobs run already.
    Jobs(u32),
    /// Too many pictures a minute: again after this time.
    Pictures(Duration),
}

/// What one key has used.
#[derive(Debug, Default)]
pub struct Usage(Mutex<Used>);

/// A call that runs, or a stream that listens. When it is dropped, there is room for another one.
#[derive(Debug)]
pub struct Running<'a> {
    usage: &'a Usage,
    is_listening: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut used = self.usage.used();
        if self.is_listening {
            used.listening -= 1;
        } else {
            used.at_once -= 1;
        }
    }
}

impl Usage {
    fn used(&self) -> MutexGuard<'_, Used> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins a call.
    pub fn begin(
        &self,
        own: OwnLimits,
        limits: &Limits,
        now: Instant,
    ) -> Result<Running<'_>, Full> {
        let mut used = self.used();
        let at_once = own.calls_at_once.unwrap_or(limits.calls_at_once);
        if at_once > 0 && used.at_once >= at_once {
            return Err(Full::AtOnce(at_once));
        }
        let a_minute = own.calls_a_minute.unwrap_or(limits.calls_a_minute);
        let taken = used.calls.take(a_minute, limits.calls_in_a_row, now);
        taken.map_err(Full::Calls)?;
        used.at_once += 1;
        let is_listening = false;
        Ok(Running {
            usage: self,
            is_listening,
        })
    }

    /// Begins to listen; `None` if it does so in too many streams already.
    pub fn listen(&self) -> Option<Running<'_>> {
        /// Streams a program needs no more than one of, and it may be connected twice.
        const MOST: u32 = 4;
        let mut used = self.used();
        let is_free = used.listening < MOST;
        used.listening += u32::from(is_free);
        let is_listening = true;
        is_free.then_some(Running {
            usage: self,
            is_listening,
        })
    }

    /// Takes one picture of the limit.
    pub fn picture(&self, own: OwnLimits, limits: &Limits, now: Instant) -> Result<(), Full> {
        let a_minute = own.pictures_a_minute.unwrap_or(limits.pictures_a_minute);
        let mut used = self.used();
        let taken = used.pictures.take(a_minute, PICTURES_IN_A_ROW, now);
        taken.map_err(Full::Pictures)
    }

    /// Notes that the agent has read text of strangers.
    pub fn has_read_foreign(&self, now: Instant) {
        self.used().foreign = Some(now);
    }

    /// Whether it has done so within the last half an hour.
    pub fn is_under_influence(&self, now: Instant) -> bool {
        let read = self.used().foreign;
        read.is_some_and(|read| now.saturating_duration_since(read) < FOREIGN)
    }

    /// Lets a function run without a question until then.
    pub fn agree(&self, function: &str, until: Instant) {
        self.used().always.insert(function.to_owned(), until);
    }

    /// Whether a person has agreed to this function for a while.
    pub fn is_agreed(&self, function: &str, now: Instant) -> bool {
        let mut used = self.used();
        used.always.retain(|_, until| now < *until);
        used.always.contains_key(function)
    }

    /// Notes when, from where and by which program the key was used. A name the program tells
    /// only once stays.
    pub fn see(&self, seen: Seen, client: Option<&str>) {
        let mut used = self.used();
        used.seen = Some(seen);
        if let Some(client) = client {
            used.client = Some(cut(client));
        }
    }

    /// Notes that a program is still connected.
    pub fn stays(&self, client: Option<&str>, now: Instant) {
        let mut used = self.used();
        if let Some(list) = used.lists.get_mut(&cut(client.unwrap_or_default())) {
            list.at = now;
        }
    }

    /// Whether a program gets the short list. `decide` hears what it was told while it is connected,
    /// unless the key or the settings, which are `by`, say something else since then.
    pub fn is_short(
        &self,
        client: Option<&str>,
        by: (Listing, usize),
        now: Instant,
        decide: impl FnOnce(Option<bool>) -> bool,
    ) -> bool {
        let mut used = self.used();
        let lists = &mut used.lists;
        lists.retain(|_, list| now.saturating_duration_since(list.at) < CONNECTED);
        let client = cut(client.unwrap_or_default());
        let before = lists.get(&client).filter(|list| list.by == by);
        let is_short = decide(before.map(|list| list.is_short));
        if lists.len() >= MOST_PROGRAMS && !lists.contains_key(&client) {
            let oldest = lists.iter().min_by_key(|(_, list)| list.at);
            let oldest = oldest.map(|(client, _)| client.clone());
            oldest.and_then(|client| lists.remove(&client));
        }
        let at = now;
        lists.insert(client, List { is_short, by, at });
        is_short
    }

    /// When and from where the key was used last since the start.
    pub fn seen(&self) -> Option<Seen> {
        self.used().seen.clone()
    }

    /// The program of the agent, by its own word.
    pub fn client(&self) -> Option<String> {
        self.used().client.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_hold_and_leave_room_again() {
        let (usage, start) = (Usage::default(), Instant::now());
        let limits = Limits {
            calls_a_minute: 60,
            calls_in_a_row: 3,
            calls_at_once: 2,
            ..Limits::default()
        };
        let own = OwnLimits::default();
        let one = usage.begin(own, &limits, start).unwrap();
        let two = usage.begin(own, &limits, start).unwrap();
        assert_eq!(
            usage.begin(own, &limits, start).err(),
            Some(Full::AtOnce(2))
        );
        drop((one, two));
        drop(usage.begin(own, &limits, start).unwrap());
        let wait = Duration::from_secs(1);
        assert_eq!(
            usage.begin(own, &limits, start).err(),
            Some(Full::Calls(wait))
        );
        assert!(usage.begin(own, &limits, start + wait).is_ok());
        assert!(usage.begin(own, &limits, start + wait).is_err());
        let free = OwnLimits {
            calls_a_minute: Some(0),
            ..own
        };
        assert!((0..100).all(|_| usage.begin(free, &limits, start).is_ok()));
    }

    #[test]
    fn what_a_person_agrees_to_ends() {
        let (usage, start) = (Usage::default(), Instant::now());
        usage.agree("a", start + FOREIGN);
        usage.has_read_foreign(start);
        assert!(usage.is_agreed("a", start) && !usage.is_agreed("b", start));
        assert!(usage.is_under_influence(start) && !usage.is_agreed("a", start + FOREIGN));
        assert!(!usage.is_under_influence(start + FOREIGN));
    }
}
