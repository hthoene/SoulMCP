//! What has happened lately, for agents that wait for it: in memory only, and only of the kinds
//! somebody follows.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The kind that tells of the jobs of a key.
pub const JOBS: &str = "jobs.changed";

/// Events that are kept, and the bytes of all of them.
const KEPT: (usize, usize) = (1000, 1_000_000);
/// Bytes of a single one.
const LARGEST: usize = 16_000;
/// How long a kind is still kept after somebody has asked for it: an agent does something else
/// between two questions.
const FOLLOWED: Duration = Duration::from_mins(10);
/// Kinds that are followed at the same time.
const MOST_KINDS: usize = 256;

/// Something that has happened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    /// The full name of its kind: `players.joined`, `shop.sold`.
    pub kind: String,
    /// When, in seconds since 1970.
    pub at: u64,
    /// Its fields, as they are. What a key may not read is hidden when it asks.
    pub fields: Value,
    /// The id of the only key that hears of it; `None` for all.
    pub whose: Option<String>,
    /// Whether only keys that see private data hear of it.
    pub is_private: bool,
    /// Whether the others learn only the day.
    pub hides_time: bool,
}

/// Who asks, and for what.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The id of the key.
    pub id: &'a str,
    /// Whether it sees private data.
    pub sees_private: bool,
    /// The kinds.
    pub kinds: &'a [String],
    /// Only those behind this number; `None` for what happens from now on.
    pub after: Option<u64>,
    /// How many.
    pub limit: usize,
    /// How many bytes; one event is there in any case.
    pub bytes: usize,
}

/// What has happened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    /// The events with their numbers, the oldest first.
    pub events: Vec<(u64, Event)>,
    /// What to give as `after` for those behind them.
    pub last: u64,
    /// Whether some behind `after` are gone, or were not kept.
    pub missed: bool,
    /// Whether there are more already.
    pub is_more: bool,
}

#[derive(Debug)]
struct Awake {
    /// When somebody has asked for it last.
    asked: Instant,
    /// Up to this number some are gone.
    gone: u64,
    /// The same of those that only some keys hear of.
    gone_private: u64,
}

#[derive(Debug, Default)]
struct Ring {
    kept: VecDeque<(u64, usize, Event)>,
    bytes: usize,
    last: u64,
    kinds: BTreeMap<String, Awake>,
}

impl Ring {
    fn lost(&mut self, number: u64, event: &Event) {
        if let Some(kind) = self.kinds.get_mut(&event.kind) {
            if event.is_private {
                kind.gone_private = number;
            } else {
                kind.gone = number;
            }
        }
    }

    fn retain(&mut self, stays: impl Fn(&Event) -> bool) {
        self.kept.retain(|(_, _, event)| stays(event));
        self.bytes = self.kept.iter().map(|(_, bytes, _)| bytes).sum();
        if self.kept.is_empty() {
            self.kept = VecDeque::new();
        }
    }
}

/// The last events, each with a number that only goes up, also over a restart.
#[derive(Debug, Default)]
pub struct Events {
    ring: Mutex<Ring>,
    /// Rings with each event.
    bell: Condvar,
}

/// The bytes of a value in memory, roughly.
fn size(value: &Value) -> usize {
    let inside = match value {
        Value::String(text) => text.len(),
        Value::Array(all) => all.iter().map(size).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| name.len() + size(value))
            .sum(),
        _ => 0,
    };
    size_of::<Value>() + inside
}

impl Events {
    /// Begins to count at this time in seconds since 1970. After a restart the numbers are higher
    /// than all before, so whoever has followed learns that something may be missing.
    pub fn new(now: u64) -> Self {
        let ring = Ring {
            last: now.saturating_mul(1000),
            ..Ring::default()
        };
        Self {
            ring: Mutex::new(ring),
            bell: Condvar::new(),
        }
    }

    fn ring(&self) -> MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps these kinds from now on. Whether one of them was not kept until now, and the number
    /// behind which nothing of them is lost.
    pub fn follow(&self, kinds: &[String], now: Instant) -> (bool, u64) {
        let mut ring = self.ring();
        // Behind all numbers somebody may still have: what has happened meanwhile is not here.
        let (gone, mut is_new) = (ring.last + 1, false);
        for kind in kinds {
            if let Some(awake) = ring.kinds.get_mut(kind) {
                awake.asked = now;
            } else if ring.kinds.len() < MOST_KINDS {
                let awake = Awake {
                    asked: now,
                    gone,
                    gone_private: gone,
                };
                ring.kinds.insert(kind.clone(), awake);
                (ring.last, is_new) = (gone, true);
            }
        }
        (is_new, ring.last)
    }

    /// Whether somebody follows this kind.
    pub fn is_followed(&self, kind: &str) -> bool {
        self.ring().kinds.contains_key(kind)
    }

    /// The kinds somebody follows.
    pub fn followed(&self) -> Vec<String> {
        self.ring().kinds.keys().cloned().collect()
    }

    /// Tells an event, if somebody follows its kind. It never waits for whoever reads.
    pub fn tell(&self, event: Event) {
        let mut ring = self.ring();
        if !ring.kinds.contains_key(&event.kind) {
            return;
        }
        ring.last += 1;
        let number = ring.last;
        let bytes = size_of::<(u64, usize, Event)>() + event.kind.len() + size(&event.fields);
        if bytes > LARGEST {
            return ring.lost(number, &event);
        }
        ring.bytes += bytes;
        ring.kept.push_back((number, bytes, event));
        while ring.kept.len() > KEPT.0 || ring.bytes > KEPT.1 {
            let Some((number, bytes, event)) = ring.kept.pop_front() else {
                break;
            };
            ring.bytes -= bytes;
            ring.lost(number, &event);
        }
        drop(ring);
        self.bell.notify_all();
    }

    /// Notes that events of this kind were lost before they came here.
    pub fn missed(&self, kind: &str) {
        let mut ring = self.ring();
        ring.last += 1;
        let number = ring.last;
        if let Some(kind) = ring.kinds.get_mut(kind) {
            kind.gone = number;
        }
    }

    /// What has happened behind a number.
    pub fn news(&self, wanted: &Wanted<'_>) -> News {
        let ring = self.ring();
        let Some(after) = wanted.after else {
            return News {
                last: ring.last,
                ..News::default()
            };
        };
        let hears = |event: &Event| {
            let is_his = event.whose.as_deref().is_none_or(|id| id == wanted.id);
            let is_open = !event.is_private || wanted.sees_private;
            is_his && is_open && wanted.kinds.contains(&event.kind)
        };
        let awake = |kind| ring.kinds.get(kind);
        let missed = wanted
            .kinds
            .iter()
            .filter_map(awake)
            .any(|kind| after < kind.gone || wanted.sees_private && after < kind.gone_private);
        let from = ring.kept.partition_point(|(number, ..)| *number <= after);
        let (mut events, mut bytes, mut is_more) = (Vec::new(), 0, false);
        for (number, size, event) in ring.kept.range(from..) {
            if !hears(event) {
                continue;
            }
            bytes += size;
            if !events.is_empty() && (events.len() >= wanted.limit || bytes > wanted.bytes) {
                is_more = true;
                break;
            }
            events.push((*number, event.clone()));
        }
        let last = events.last().filter(|_| is_more);
        News {
            last: last.map_or(ring.last, |(number, _)| *number),
            events,
            missed,
            is_more,
        }
    }

    /// Sleeps until something happens, or so long.
    pub fn wait(&self, behind: u64, time: Duration) {
        let ring = self.ring();
        // Something that has come since the last look is no reason to sleep.
        if ring.last == behind {
            drop(self.bell.wait_timeout(ring, time));
        }
    }

    /// Wakes all who wait, so that they look whether they are still wanted.
    pub fn ring_all(&self) {
        self.bell.notify_all();
    }

    /// Forgets what only this key would hear: whoever has its new secret has asked for none of it.
    pub fn forget(&self, id: &str) {
        self.ring()
            .retain(|event| event.whose.as_deref() != Some(id));
    }

    /// Forgets what was told of a job whose answer the agent has got already.
    pub fn forget_job(&self, number: u64) {
        self.ring()
            .retain(|event| event.kind != JOBS || event.fields["job"] != number);
    }

    /// Lets the kinds rest that nobody has asked for lately or that no key may hear of any more, and
    /// forgets their events, and private ones if no key sees any. Whether one rests now.
    pub fn tidy(&self, now: Instant, hears: impl Fn(&str) -> bool, sees_private: bool) -> bool {
        let mut ring = self.ring();
        let before = ring.kinds.len();
        if before == 0 {
            return false;
        }
        ring.kinds.retain(|kind, awake| {
            now.saturating_duration_since(awake.asked) < FOLLOWED && hears(kind)
        });
        let has_changed = ring.kinds.len() < before;
        let has_private = !sees_private && ring.kept.iter().any(|(_, _, event)| event.is_private);
        if has_changed || has_private {
            let kinds: Vec<_> = ring.kinds.keys().cloned().collect();
            ring.retain(|event| kinds.contains(&event.kind) && (sees_private || !event.is_private));
        }
        has_changed
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(kind: &str, text: &str) -> Event {
        Event {
            kind: kind.to_owned(),
            fields: json!({ "text": text }),
            ..Event::default()
        }
    }

    fn wanted(kinds: &[String], after: Option<u64>) -> Wanted<'_> {
        Wanted {
            id: "k",
            sees_private: false,
            kinds,
            after,
            limit: 2000,
            bytes: 10_000_000,
        }
    }

    #[test]
    fn only_what_is_followed_is_kept_and_gaps_are_told() {
        let (events, now) = (Events::new(5), Instant::now());
        let kinds = ["a.b".to_owned()];
        events.tell(event("a.b", "nobody listens"));
        let news = events.news(&wanted(&kinds, Some(5000)));
        assert_eq!((news.events.len(), news.last), (0, 5000));
        assert_eq!(events.follow(&kinds, now), (true, 5001));
        assert_eq!(events.follow(&kinds, now), (false, 5001));
        assert!(events.news(&wanted(&kinds, Some(5000))).missed);
        let start = events.news(&wanted(&kinds, None)).last;
        events.tell(event("a.b", "one"));
        events.tell(event("a.c", "of another kind"));
        let news = events.news(&wanted(&kinds, Some(start)));
        assert_eq!(
            (news.events.len(), news.last, news.missed),
            (1, start + 1, false)
        );
        assert_eq!(events.news(&wanted(&kinds, None)).events, []);

        for _ in 0..KEPT.0 {
            events.tell(event("a.b", "more"));
        }
        let news = events.news(&wanted(&kinds, Some(start)));
        assert!(news.missed && news.events.len() == KEPT.0);
        assert!(!events.news(&wanted(&kinds, Some(start + 1))).missed);
        // One that is too long is told as a gap, and very long ones push each other out.
        events.tell(event("a.b", &"x".repeat(LARGEST)));
        let last = events.news(&wanted(&kinds, None)).last;
        assert!(events.news(&wanted(&kinds, Some(last - 1))).missed);
        for _ in 0..100 {
            events.tell(event("a.b", &"x".repeat(LARGEST - 1000)));
        }
        assert!(events.ring().bytes <= KEPT.1);

        // From before a restart.
        let after = Events::new(1_000_000);
        after.follow(&kinds, now);
        assert!(after.news(&wanted(&kinds, Some(last))).missed);
    }

    #[test]
    fn an_answer_goes_on_where_it_was_cut() {
        let events = Events::new(0);
        let kinds = ["a.b".to_owned(), "a.c".to_owned()];
        events.follow(&kinds, Instant::now());
        for text in ["1", "2", "3"] {
            events.tell(event("a.b", text));
        }
        let mut few = wanted(&kinds, Some(0));
        few.limit = 2;
        let news = events.news(&few);
        assert_eq!((news.events.len(), news.last, news.is_more), (2, 3, true));
        few.after = Some(3);
        let news = events.news(&few);
        assert_eq!((news.events.len(), news.last, news.is_more), (1, 4, false));
        (few.after, few.bytes) = (Some(0), 1);
        assert_eq!(events.news(&few).events.len(), 1);
    }

    #[test]
    fn nobody_hears_what_is_not_for_them() {
        let (events, now) = (Events::new(0), Instant::now());
        let kinds = ["a.b".to_owned(), JOBS.to_owned()];
        events.follow(&kinds, now);
        events.tell(Event {
            is_private: true,
            ..event("a.b", "whispered")
        });
        for id in ["k", "other"] {
            events.tell(Event {
                whose: Some(id.to_owned()),
                fields: json!({ "job": 7 }),
                ..event(JOBS, "")
            });
        }
        let mine = wanted(&kinds, Some(0));
        let private = Wanted {
            sees_private: true,
            ..mine
        };
        assert_eq!(events.news(&mine).events.len(), 1);
        assert_eq!(events.news(&private).events.len(), 2);
        // No key sees private things any more.
        assert!(!events.tidy(now, |_| true, false));
        assert_eq!(events.news(&private).events.len(), 1);
        events.forget("k");
        assert_eq!(events.news(&private).events.len(), 0);
        events.forget_job(7);
        assert_eq!(events.ring().bytes, 0);
    }

    #[test]
    fn a_kind_rests_when_nobody_asks_or_may() {
        let (events, now) = (Events::new(0), Instant::now());
        let kinds = ["a.b".to_owned(), "a.c".to_owned()];
        events.follow(&kinds, now);
        events.tell(event("a.b", "x"));
        assert!(events.tidy(now, |kind| kind != "a.c", true));
        assert_eq!(events.followed(), ["a.b"]);
        assert!(!events.tidy(now, |_| true, true));
        assert!(events.tidy(now + FOLLOWED, |_| true, true));
        assert!(events.followed().is_empty() && events.ring().kept.is_empty());
        // What was meanwhile nobody has kept.
        let last = events.news(&wanted(&kinds, None)).last;
        events.follow(&kinds, now);
        assert!(events.news(&wanted(&kinds, Some(last))).missed);
        let last = events.news(&wanted(&kinds, None)).last;
        assert!(!events.news(&wanted(&kinds, Some(last))).missed);
    }
}
