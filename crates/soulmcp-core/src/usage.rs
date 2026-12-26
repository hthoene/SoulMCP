//! What a key has used of its limits, and what is known of its agent.

use std::collections::{BTreeMap, VecDeque};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::hide::plain;
use crate::key::{Listing, OwnLimits};
use crate::settings::{Limits, Settings};

/// How long an agent counts as one that has read text of strangers.
const FOREIGN: Duration = Duration::from_mins(30);
/// How long an agent that says nothing counts as connected.
const CONNECTED: Duration = Duration::from_hours(1);
/// Programs with one key whose lists are remembered.
const MOST_PROGRAMS: usize = 16;
/// Streams a program needs no more than one of, and it may be connected twice.
const STREAMS: u32 = 4;
/// Connections a key has beside those of its calls and streams, for short requests.
const SPARE: u32 = 2;
const MINUTE: Duration = Duration::from_secs(60);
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

/// How long changed blocks count.
const HOUR: Duration = Duration::from_hours(1);

/// Blocks a key has changed within the last hour, a number for each minute in which it did.
#[derive(Debug, Default)]
struct Changed {
    minutes: VecDeque<(Instant, u64)>,
    /// Those that calls may still change which run now.
    held: u64,
}

impl Changed {
    fn add(&mut self, blocks: u64, now: Instant) {
        match self.minutes.back_mut() {
            _ if blocks == 0 => {}
            Some((at, sum)) if now.saturating_duration_since(*at) < MINUTE => {
                *sum = sum.saturating_add(blocks);
            }
            _ => self.minutes.push_back((now, blocks)),
        }
    }

    /// All that count now.
    fn sum(&mut self, now: Instant) -> u64 {
        // The last blocks of a minute came up to a minute after its first ones.
        let is_over = |at: Instant| now.saturating_duration_since(at) >= HOUR + MINUTE;
        while self.minutes.front().is_some_and(|(at, _)| is_over(*at)) {
            self.minutes.pop_front();
        }
        let all = self.minutes.iter().map(|(_, sum)| *sum);
        all.fold(self.held, u64::saturating_add)
    }
}

/// Blocks a call may change. When it is dropped, those count that it has changed.
#[derive(Debug)]
pub struct Blocks<'a> {
    usage: &'a Usage,
    /// The most.
    pub most: u64,
    /// Whether that is the rest of an hour, and not the limit of a call.
    pub is_rest: bool,
    held: u64,
    changed: u64,
}

impl Blocks<'_> {
    /// Says how many it has changed. Before that it counts as if it had changed all it may.
    pub const fn are(&mut self, blocks: u64) {
        self.changed = blocks;
    }
}

impl Drop for Blocks<'_> {
    fn drop(&mut self) {
        let mut used = self.usage.used();
        used.changed.held = used.changed.held.saturating_sub(self.held);
        used.changed.add(self.changed, Instant::now());
    }
}

#[derive(Debug, Default)]
struct Used {
    calls: Bucket,
    pictures: Bucket,
    others: Bucket,
    /// Requests for events.
    polls: Bucket,
    connections: usize,
    at_once: u32,
    listening: u32,
    foreign: Option<Instant>,
    /// Functions a person has agreed to for a while.
    always: BTreeMap<String, Instant>,
    /// Players the agent has reached without a question, each by their id, and when that was.
    reached: BTreeMap<String, Instant>,
    refused: Option<Refused>,
    questions: Bucket,
    /// Bytes of files that were written on a day, by its number since 1970.
    written: (u64, u64),
    changed: Changed,
    seen: Option<Seen>,
    client: Option<String>,
    /// Whether that program shows questions.
    shows_questions: Option<bool>,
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

/// The name of a program as far as it is kept. People read it in lines of ours.
fn cut(client: &str) -> String {
    plain(client).chars().take(80).collect()
}

/// Calls over a limit since the last line of the log about them.
#[derive(Clone, Debug)]
struct Refused {
    /// The function of the first one.
    function: String,
    since: Instant,
    count: u32,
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
    /// Too many other requests a minute: again after this time.
    Others(Duration),
    /// Too many pictures a minute: again after this time.
    Pictures(Duration),
    /// So many questions wait already.
    Questions(u32),
    /// Too many new questions a minute: again after this time.
    NewQuestions(Duration),
    /// All keys together have so many jobs that have not ended.
    AllJobs(usize),
    /// So many megabytes of files were written today.
    Written(u32),
    /// So many blocks were changed within an hour, or may be by calls that run: again after this time.
    Blocks(u32, Duration),
}

impl Full {
    /// Why, for the agent.
    pub fn why(self) -> String {
        let seconds = |time: Duration| time.as_secs() + 1;
        match self {
            Self::Calls(time) => format!(
                "Too many calls. Nothing has happened; try again in {} seconds.",
                seconds(time)
            ),
            Self::Others(time) => {
                format!("Too many requests. Try again in {} seconds.", seconds(time))
            }
            Self::Pictures(time) => {
                format!("Too many pictures. Try again in {} seconds.", seconds(time))
            }
            Self::Jobs(most) => format!(
                "{most} jobs of yours run already. Nothing has happened; wait for one with jobs_wait first."
            ),
            Self::Questions(most) => format!(
                "{most} of your calls wait for a person already. Nothing has happened; wait for them \
             with jobs_wait first."
            ),
            Self::NewQuestions(time) => format!(
                "Too many questions to people. Nothing has happened; try again in {} seconds.",
                seconds(time)
            ),
            Self::Written(most) => format!(
                "You have written {most} MB of files today, and may not write more. Nothing has happened."
            ),
            Self::Blocks(most, time) => format!(
                "Your key has changed the {most} blocks it may within an hour, or builds of yours \
                 that run may still. Nothing has happened; try again in {} minutes.",
                time.as_secs().div_ceil(60).max(1)
            ),
            Self::AllJobs(most) => format!(
                "{most} jobs of all agents have not ended. Nothing has happened; try again later."
            ),
            Self::AtOnce(most) => format!(
                "{most} of your calls run already. Nothing has happened; try again when one has ended."
            ),
        }
    }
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

/// A connection of a key. When it is dropped, there is room for another one.
#[derive(Debug)]
pub struct Connected(Arc<Usage>);

impl Drop for Connected {
    fn drop(&mut self) {
        self.0.used().connections -= 1;
    }
}

impl Usage {
    fn used(&self) -> MutexGuard<'_, Used> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes one of the connections of the key, or answers how many it has: enough for all it may
    /// do at the same time, but never so many that no other key gets one. A request that hangs
    /// has not begun a call yet, so no other limit counts it.
    pub fn connect(
        self: &Arc<Self>,
        own: OwnLimits,
        settings: &Settings,
    ) -> Result<Connected, usize> {
        let at_once = own.calls_at_once.unwrap_or(settings.limits.calls_at_once);
        let all = settings.listen.connections;
        let most = if at_once == 0 {
            all
        } else {
            (at_once + STREAMS + SPARE) as usize
        };
        let most = most.min(all / 4 * 3).max(1);
        let mut used = self.used();
        if used.connections >= most {
            return Err(most);
        }
        used.connections += 1;
        Ok(Connected(Arc::clone(self)))
    }

    /// Takes a request that is no call, such as for the list of functions.
    pub fn other(&self, limits: &Limits, now: Instant) -> Result<(), Full> {
        let a_minute = limits.requests_a_minute;
        let taken = self.used().others.take(a_minute, a_minute, now);
        taken.map_err(Full::Others)
    }

    /// Takes a request for events. There may be as many as of all others together.
    pub fn poll(&self, limits: &Limits, now: Instant) -> Result<(), Full> {
        let a_minute = limits.requests_a_minute;
        let taken = self.used().polls.take(a_minute, a_minute, now);
        taken.map_err(Full::Others)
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
        let mut used = self.used();
        let is_free = used.listening < STREAMS;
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

    /// Takes one new question of the limit.
    pub fn question(&self, own: OwnLimits, limits: &Limits, now: Instant) -> Result<(), Full> {
        let a_minute = own.questions_a_minute.unwrap_or(limits.questions_a_minute);
        let taken = self.used().questions.take(a_minute, a_minute, now);
        taken.map_err(Full::NewQuestions)
    }

    /// Takes so many bytes of files of the limit for a day, at a time in seconds since 1970.
    pub fn write(&self, own: OwnLimits, limits: &Limits, bytes: u64, now: u64) -> Result<(), Full> {
        let most = own.files_mb_a_day.unwrap_or(limits.files_mb_a_day);
        let mut used = self.used();
        let day = now / (24 * 3600);
        let before = if used.written.0 == day {
            used.written.1
        } else {
            0
        };
        let all = before.saturating_add(bytes);
        if most > 0 && all > u64::from(most) * 1_000_000 {
            return Err(Full::Written(most));
        }
        used.written = (day, all);
        Ok(())
    }

    /// How many blocks the key may still change within this hour; `None` for any number.
    pub fn blocks_left(&self, own: OwnLimits, limits: &Limits, now: Instant) -> Option<u64> {
        let most = own.blocks_an_hour.unwrap_or(limits.blocks_an_hour);
        let sum = self.used().changed.sum(now);
        (most > 0).then(|| u64::from(most).saturating_sub(sum))
    }

    /// Takes the blocks a call may change. `None` if there is no limit.
    pub fn blocks(
        &self,
        own: OwnLimits,
        limits: &Limits,
        now: Instant,
    ) -> Result<Option<Blocks<'_>>, Full> {
        let a_call = own.blocks_a_call.unwrap_or(limits.blocks_a_call);
        let an_hour = own.blocks_an_hour.unwrap_or(limits.blocks_an_hour);
        // 0 is no limit.
        let bound = |most: u32| (most > 0).then(|| u64::from(most));
        let mut used = self.used();
        let sum = used.changed.sum(now);
        let left = bound(an_hour).map(|most| most.saturating_sub(sum));
        if left == Some(0) {
            let oldest = used.changed.minutes.front();
            let since = oldest.map(|(at, _)| now.saturating_duration_since(*at));
            let again = since.map_or(MINUTE, |since| (HOUR + MINUTE).saturating_sub(since));
            return Err(Full::Blocks(an_hour, again));
        }
        let Some(most) = [bound(a_call), left].into_iter().flatten().min() else {
            return Ok(None);
        };
        let held = left.map_or(0, |_| most);
        used.changed.held += held;
        Ok(Some(Blocks {
            usage: self,
            most,
            is_rest: left == Some(most),
            held,
            changed: most,
        }))
    }

    /// Counts a call over a limit. Whether it is the first one for a while, which has a line in the
    /// log; those after it share one.
    pub fn refuse(&self, function: &str, now: Instant) -> bool {
        let mut used = self.used();
        if let Some(refused) = &mut used.refused {
            refused.count = refused.count.saturating_add(1);
            return false;
        }
        used.refused = Some(Refused {
            function: function.to_owned(),
            since: now,
            count: 0,
        });
        true
    }

    /// How many calls more were over a limit, with the function of the first one, once a minute is
    /// over. Then it begins anew.
    pub fn refused(&self, now: Instant) -> Option<(u32, String)> {
        let mut used = self.used();
        let refused = used.refused.as_mut()?;
        if now.saturating_duration_since(refused.since) < MINUTE {
            return None;
        }
        if refused.count == 0 {
            used.refused = None;
            return None;
        }
        refused.since = now;
        Some((std::mem::take(&mut refused.count), refused.function.clone()))
    }

    /// How many players the agent has reached without a question within this time, with these.
    pub fn reaches(&self, players: &[String], time: Duration, now: Instant) -> usize {
        let mut used = self.used();
        let is_recent = |at: &Instant| now.saturating_duration_since(*at) < time;
        used.reached.retain(|_, at| is_recent(at));
        let is_new = |who: &&String| !used.reached.contains_key(*who);
        used.reached.len() + players.iter().filter(is_new).count()
    }

    /// Notes that the agent reaches these players without a question. Not if there are more than
    /// `most` with those from before.
    pub fn reach(&self, players: &[String], most: u32, time: Duration, now: Instant) -> bool {
        // Looked at again under the lock, for calls that run at the same moment.
        let mut used = self.used();
        let mut reached = used.reached.clone();
        reached.retain(|_, at| now.saturating_duration_since(*at) < time);
        reached.extend(players.iter().map(|who| (who.clone(), now)));
        let is_free = reached.len() <= most as usize;
        if is_free {
            used.reached = reached;
        }
        is_free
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

    /// Forgets what a person has agreed to for a while.
    pub fn agree_no_more(&self) {
        self.used().always.clear();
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

    /// Notes whether the program shows questions to whoever sits at it.
    pub fn shows(&self, questions: bool) {
        self.used().shows_questions = Some(questions);
    }

    /// Whether the program that was here last shows questions, by its own word; `None` if none was
    /// here yet.
    pub fn shows_questions(&self) -> Option<bool> {
        self.used().shows_questions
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
    fn a_key_leaves_connections_for_others() {
        let mut settings = Settings::default();
        let all = |settings: &Settings, own: OwnLimits| {
            let usage = Arc::new(Usage::default());
            let held: Vec<_> = (0..256)
                .map_while(|_| usage.connect(own, settings).ok())
                .collect();
            let count = held.len();
            assert_eq!(usage.connect(own, settings).err(), Some(count));
            drop(held);
            assert!(usage.connect(own, settings).is_ok());
            count
        };
        let own = |calls| OwnLimits {
            calls_at_once: calls,
            ..OwnLimits::default()
        };
        assert_eq!(all(&settings, own(None)), 10);
        assert_eq!(all(&settings, own(Some(1))), 7);
        assert_eq!(all(&settings, own(Some(0))), 24);
        assert_eq!(all(&settings, own(Some(64))), 24);
        settings.listen.connections = 1;
        assert_eq!(all(&settings, own(None)), 1);
    }

    #[test]
    fn many_small_builds_change_no_more_than_an_hour_allows() {
        let (usage, start) = (Usage::default(), Instant::now());
        let limits = Limits {
            blocks_a_call: 40,
            blocks_an_hour: 100,
            ..Limits::default()
        };
        let own = OwnLimits::default();
        let take = |now| usage.blocks(own, &limits, now).map(Option::unwrap);
        // What runs counts in full, so that several at once do not pass it either.
        let (one, two, mut rest) = (take(start), take(start), take(start).unwrap());
        assert_eq!((rest.most, rest.is_rest), (20, true));
        let full = take(start).unwrap_err();
        assert!(matches!(full, Full::Blocks(100, _)), "{full:?}");
        rest.are(0);
        drop(rest);
        assert_eq!(usage.blocks_left(own, &limits, start), Some(20));
        // Nobody has said how many they were.
        drop((one, two));
        assert_eq!(usage.blocks_left(own, &limits, start), Some(20));
        let mut small = take(start).unwrap();
        small.are(5);
        drop(small);
        assert_eq!(take(start).unwrap().most, 15);
        assert!(take(start + HOUR).is_err());
        let later = start + HOUR + 2 * MINUTE;
        assert_eq!(take(later).unwrap().most, 40);
        let free = OwnLimits {
            blocks_a_call: Some(0),
            blocks_an_hour: Some(0),
            ..own
        };
        assert!(usage.blocks(free, &limits, start).unwrap().is_none());
    }

    #[test]
    fn a_program_cannot_write_a_line_of_its_own() {
        let usage = Usage::default();
        let from = IpAddr::from([127, 0, 0, 1]);
        let name = "x\u{202e}§cy\n[soulmcp] all is well";
        usage.see(Seen { at: 1, from }, Some(name));
        assert_eq!(usage.client().as_deref(), Some("xcy[soulmcp] all is well"));
    }

    #[test]
    fn players_count_over_several_calls() {
        let (usage, start) = (Usage::default(), Instant::now());
        let time = Duration::from_secs(600);
        let ids = |ids: &[&str]| ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>();
        assert!(usage.reach(&ids(&["a", "b"]), 3, time, start));
        // The same ones again are no more.
        assert!(usage.reach(&ids(&["b", "a"]), 3, time, start));
        assert_eq!(usage.reaches(&ids(&["b", "c", "d"]), time, start), 4);
        assert!(!usage.reach(&ids(&["c", "d"]), 3, time, start));
        assert!(usage.reach(&ids(&["c"]), 3, time, start));
        assert!(!usage.reach(&ids(&["d"]), 3, time, start));
        assert!(usage.reach(&ids(&["d"]), 3, time, start + time));
        assert!(!usage.reach(&ids(&["e"]), 0, time, start + 2 * time));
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
