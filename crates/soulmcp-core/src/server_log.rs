//! The log of the server, `logs/latest.log`, read from its end.
//!
//! A line is `[14:03:55] [Server thread/WARN]: text`, in the time of the server and without a day;
//! what follows with another beginning belongs to it. Soulshale begins a new file with each day in
//! UTC, so all of a file is of the day it was last written.

mod about;
mod own;

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};

use about::About;

use crate::hide::Hide;

/// How much is read at once.
const BLOCK: u64 = 64 * 1024;
/// How much is read for one answer. With more there is a next one.
const MOST_BYTES: u64 = 4 * 1024 * 1024;
/// Letters of an entry that are told: enough for a message and where in a program it happened.
const MOST_LETTERS: usize = 600;
/// What an entry takes in an answer besides its text.
const AROUND: usize = 110;
/// Names of plugins that are told if nothing was found for one.
const MOST_NAMES: usize = 50;
const DAY: u64 = 24 * 3600;

/// How bad a line is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Each step.
    #[default]
    Trace,
    /// For whoever looks for a mistake.
    Debug,
    /// What happens.
    Info,
    /// Something may be wrong.
    Warn,
    /// Something is wrong.
    Error,
}

/// What is looked for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// This level and worse ones.
    pub level: Level,
    /// Not before this time, in seconds since 1970.
    pub since: Option<u64>,
    /// Not after this time.
    pub until: Option<u64>,
    /// Only lines of this plugin, whatever the case of the letters.
    pub plugin: Option<&'a str>,
    /// Only lines with this text, whatever the case. It is looked for in what is shown, so that
    /// nobody can guess what is hidden.
    pub text: Option<&'a str>,
    /// How many entries.
    pub limit: usize,
    /// How long they may be together in the answer.
    pub bytes: usize,
    /// Only what stands before this place: [`Found::next`] of the answer before.
    pub before: Option<u64>,
    /// Whether lines of the chat are among them.
    pub sees_chat: bool,
    /// Whether the time stands with lines about who came and went. Otherwise only the day does, and
    /// they stand at the end of the first page, whatever its limit: their place between the others
    /// would tell the time, and so would `since` and `until`, with which there are none.
    pub sees_comings: bool,
}

/// A line, or several that differ only in numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// When it came last, in seconds since 1970.
    pub at: u64,
    /// When it came first, as far as was read.
    pub first: u64,
    /// Whether these are only the day.
    pub is_day: bool,
    /// How often it came.
    pub times: u32,
    /// How bad it is.
    pub level: Level,
    /// Who has written it, if a plugin has.
    pub plugin: Option<String>,
    /// What it says, the last time it came.
    pub text: String,
}

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The newest first.
    pub entries: Vec<Entry>,
    /// How many more lines tell who came and went.
    pub more_comings: u32,
    /// Where to go on if there may be more.
    pub next: Option<u64>,
    /// When the file begins.
    pub begins: Option<u64>,
    /// Plugins that have written something, if nothing was found.
    pub plugins: Vec<String>,
}

/// A line that the server has written just now, as agents may hear of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    /// Who has written it, if a plugin has.
    pub plugin: Option<String>,
    /// What it says. What a key may not read is hidden in it only when it asks.
    pub text: String,
    /// Whether it tells who came or went, so that not everybody may know when.
    pub is_coming: bool,
}

/// A line of the console for agents that wait for it, or `None` for one of the chat, which has a
/// kind of event of its own. `plugin` is who has written it, empty for the server.
pub fn live(plugin: &str, text: &str, is_player: &dyn Fn(&str) -> bool) -> Option<Live> {
    // All plugins in Java come from one, each with its name in front.
    let (plugin, text) = match plugin {
        "" | "openbukkit" => {
            let (name, text) = by(text);
            (name.or(Some(plugin)).filter(|name| !name.is_empty()), text)
        }
        _ => (Some(plugin), text),
    };
    let about = About::of(text, is_player);
    if about == About::Chat {
        return None;
    }
    let is_own = plugin.is_some_and(|plugin| plugin.eq_ignore_ascii_case(own::PLUGIN));
    Some(Live {
        plugin: plugin.map(str::to_owned),
        text: if is_own {
            own::without_input(text)
        } else {
            text.to_owned()
        },
        is_coming: about == About::Coming,
    })
}

/// What two entries have in common that say the same.
type Same = (Level, Option<String>, String);

/// Entries, as many as there is room for.
struct Page {
    entries: Vec<Entry>,
    places: HashMap<Same, usize>,
    limit: usize,
    bytes: usize,
}

impl Page {
    fn new(limit: usize, bytes: usize) -> Self {
        let (entries, places) = (Vec::new(), HashMap::new());
        Self {
            entries,
            places,
            limit,
            bytes,
        }
    }

    /// Adds an entry, or counts it if it is there already. One has room in any case; otherwise it
    /// comes back.
    fn add(&mut self, mut entry: Entry) -> Option<Entry> {
        let text = without_numbers(&entry.text);
        let same = (entry.level, entry.plugin.clone(), text);
        let place = self.places.get(&same);
        if let Some(known) = place.and_then(|place| self.entries.get_mut(*place)) {
            known.times += 1;
            known.first = entry.at;
            return None;
        }
        entry.text = shortened(entry.text);
        let bytes = entry.text.len() + AROUND;
        let is_full = self.entries.len() >= self.limit || bytes > self.bytes;
        if is_full && !self.entries.is_empty() {
            return Some(entry);
        }
        self.bytes = self.bytes.saturating_sub(bytes);
        self.places.insert(same, self.entries.len());
        self.entries.push(entry);
        None
    }
}

/// Reads a log of this length that was last written at this time, in seconds since 1970. `None` if
/// it has begun anew since [`Wanted::before`] was told. `is_player` knows the names of players.
pub fn read(
    mut file: impl Read + Seek,
    length: u64,
    written: u64,
    wanted: &Wanted<'_>,
    hide: &mut Hide,
    is_player: &dyn Fn(&str) -> bool,
) -> io::Result<Option<Found>> {
    let end = wanted.before.unwrap_or(length);
    if end > length || !begins_a_line(&mut file, end)? {
        return Ok(None);
    }
    let clock = Clock::read(&mut file, length, written)?;
    let mut found = Found {
        begins: begin(&mut file)?.map(|time| clock.at(time)),
        ..Found::default()
    };
    let mut lines = Backwards::new(file, end);
    let is_first = wanted.before.or(wanted.since).or(wanted.until).is_none();
    let tells_days = is_first && !wanted.sees_comings;
    let for_days = if tells_days { wanted.bytes / 4 } else { 0 };
    let mut page = Page::new(wanted.limit, wanted.bytes - for_days);
    let mut days = Page::new(wanted.limit, for_days);
    let (mut behind, mut is_full) = (Vec::new(), false);
    // The beginning of the last entry that was looked at.
    let mut from = end;
    while let Some((start, line)) = lines.next()? {
        if end - start > MOST_BYTES {
            if is_full {
                break;
            }
            found.next = Some(from).filter(|from| *from < end);
            // One entry is longer than all that is read for an answer: it is left out.
            found.next = found.next.or(Some(start));
            break;
        }
        let Some(head) = Head::read(&line) else {
            behind.push(line);
            continue;
        };
        let more = std::mem::take(&mut behind);
        let (at, before) = (clock.at(head.time), from);
        from = start;
        if wanted.since.is_some_and(|since| at < since) {
            break;
        }
        if head.level < wanted.level || wanted.until.is_some_and(|until| at > until) {
            continue;
        }
        let is_shown = wanted.sees_chat && wanted.sees_comings;
        let about = (!is_shown).then(|| About::of(head.text, is_player));
        let is_day = about == Some(About::Coming) && !wanted.sees_comings;
        if about == Some(About::Chat) && !wanted.sees_chat || is_day && !tells_days {
            continue;
        }
        if is_full && !is_day {
            continue;
        }
        let (plugin, text) = by(head.text);
        if let Some(plugin) = plugin
            && found.plugins.len() < MOST_NAMES
            && !found.plugins.iter().any(|known| known == plugin)
        {
            found.plugins.push(plugin.to_owned());
        }
        let is_by = |name: &str| plugin.is_some_and(|plugin| plugin.eq_ignore_ascii_case(name));
        if wanted.plugin.is_some_and(|name| !is_by(name)) {
            continue;
        }
        let mut whole = text.to_owned();
        for line in more.iter().rev() {
            whole.push('\n');
            whole.push_str(line.trim_end());
        }
        let is_own = is_by(own::PLUGIN) && head.level <= Level::Info;
        if is_own && !hide.sees_private() {
            // With its indent, which only lines have that belong to one before.
            whole = own::without_input(whole.trim_end());
        }
        let text = hide.text(whole.trim());
        let has = |part: &str| text.to_lowercase().contains(&part.to_lowercase());
        if wanted.text.is_some_and(|part| !has(part)) {
            continue;
        }
        let at = if is_day { at - at % DAY } else { at };
        let entry = Entry {
            at,
            first: at,
            is_day,
            times: 1,
            level: head.level,
            plugin: plugin.map(str::to_owned),
            text,
        };
        if is_day {
            found.more_comings += u32::from(days.add(entry).is_some());
        } else if page.add(entry).is_some() {
            found.next = Some(before);
            is_full = true;
            if !tells_days {
                break;
            }
        }
    }
    found.entries = page.entries;
    found.entries.append(&mut days.entries);
    if found.entries.is_empty() {
        found.plugins.sort_unstable();
    } else {
        found.plugins.clear();
    }
    Ok(Some(found))
}

/// The beginning of a line.
struct Head<'a> {
    /// Seconds of the day, in the time of the server.
    time: u64,
    level: Level,
    text: &'a str,
}

impl<'a> Head<'a> {
    fn read(line: &'a str) -> Option<Self> {
        let (time, rest) = line.strip_prefix('[')?.split_once("] [")?;
        let mut parts = time.split(':').map(|part| part.parse::<u64>().ok());
        let time = parts.next()?? * 3600 + parts.next()?? * 60 + parts.next()??;
        if parts.next().is_some() || time >= DAY {
            return None;
        }
        let (before, text) = rest.split_once("]: ").or_else(|| {
            let whole = rest.strip_suffix("]:")?;
            Some((whole, ""))
        })?;
        let level = match before.rsplit('/').next()? {
            "TRACE" => Level::Trace,
            "DEBUG" => Level::Debug,
            "INFO" => Level::Info,
            "WARN" => Level::Warn,
            "ERROR" | "FATAL" => Level::Error,
            _ => return None,
        };
        Some(Self { time, level, text })
    }
}

/// The plugin that has written a text, and what it says: `[shop] Sold out`.
fn by(text: &str) -> (Option<&str>, &str) {
    let is_name = |name: &str| {
        let is_part = |c: char| c.is_ascii_alphanumeric() || "_-.+".contains(c);
        (1..=64).contains(&name.len()) && name.chars().all(is_part)
    };
    let parts = text
        .strip_prefix('[')
        .and_then(|text| text.split_once("] "));
    match parts.filter(|(name, _)| is_name(name)) {
        Some((name, text)) => (Some(name), text),
        None => (None, text),
    }
}

/// What two lines have in common that say the same with other numbers.
fn without_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

fn shortened(text: String) -> String {
    let more = text.chars().count().saturating_sub(MOST_LETTERS);
    if more == 0 {
        return text;
    }
    let start: String = text.chars().take(MOST_LETTERS).collect();
    format!("{start}… ({more} more letters)")
}

/// Makes times of UTC of what stands in the file.
#[derive(Clone, Copy, Debug)]
struct Clock {
    /// When the file was last written.
    written: u64,
    /// Seconds of a day the server is ahead of UTC.
    ahead: u64,
}

impl Clock {
    /// The last line was written when the file was, which tells how far the clock of the server is
    /// from UTC. That is always a multiple of a quarter of an hour.
    fn read(file: &mut (impl Read + Seek), length: u64, written: u64) -> io::Result<Self> {
        const QUARTER: u64 = 900;
        let mut lines = Backwards::new(file, length);
        let mut ahead = 0;
        while let Some((start, line)) = lines.next()? {
            if let Some(head) = Head::read(&line) {
                let apart = (head.time + DAY - written % DAY) % DAY;
                ahead = (apart + QUARTER / 2) / QUARTER * QUARTER % DAY;
                break;
            }
            if length - start > MOST_BYTES {
                break;
            }
        }
        Ok(Self { written, ahead })
    }

    fn at(self, time: u64) -> u64 {
        let at = self.written - self.written % DAY + (time + DAY - self.ahead) % DAY;
        // Written right after midnight, logged before it.
        if at > self.written + 60 {
            at.saturating_sub(DAY)
        } else {
            at
        }
    }
}

/// The time of the first line.
fn begin(file: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    file.seek(SeekFrom::Start(0))?;
    let mut start = Vec::new();
    file.take(4096).read_to_end(&mut start)?;
    let start = String::from_utf8_lossy(&start);
    let first = start.lines().find_map(Head::read);
    Ok(first.map(|head| head.time))
}

/// Whether a line begins at this place, or the file ends there.
fn begins_a_line(file: &mut (impl Read + Seek), at: u64) -> io::Result<bool> {
    let Some(before) = at.checked_sub(1) else {
        return Ok(true);
    };
    if file.seek(SeekFrom::End(0))? == at {
        return Ok(true);
    }
    file.seek(SeekFrom::Start(before))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    Ok(last == *b"\n")
}

/// The lines of a file from a place backwards.
struct Backwards<F> {
    file: F,
    /// Where `bytes` begin in the file.
    from: u64,
    bytes: Vec<u8>,
}

impl<F: Read + Seek> Backwards<F> {
    const fn new(file: F, end: u64) -> Self {
        Self {
            file,
            from: end,
            bytes: Vec::new(),
        }
    }

    /// Where the next line begins, and the line.
    fn next(&mut self) -> io::Result<Option<(u64, String)>> {
        loop {
            // The last sign is the end of the line itself.
            let inside = self.bytes.len().saturating_sub(1);
            let end = self.bytes.iter().take(inside).rposition(|b| *b == b'\n');
            if end.is_none() && self.from > 0 {
                // Twice as much each time, so that a very long line is not copied over and over.
                let size = BLOCK.max(self.bytes.len() as u64).min(self.from);
                self.from -= size;
                self.file.seek(SeekFrom::Start(self.from))?;
                let mut block = Vec::new();
                let read = (&mut self.file).take(size).read_to_end(&mut block)?;
                if read as u64 != size {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                block.append(&mut self.bytes);
                self.bytes = block;
                continue;
            }
            if self.bytes.is_empty() {
                return Ok(None);
            }
            let start = end.map_or(0, |end| end + 1);
            let line = self.bytes.split_off(start);
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']).to_owned();
            return Ok(Some((self.from + start as u64, line)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::time;

    const LOG: &str = "\
[11:00:00] [main/INFO]: Starting
[11:00:01] [Server thread/INFO]: [shop] Loaded 12 goods
[11:30:00] [Server thread/WARN]: Can't keep up! 2034 ms behind
[11:31:00] [Server thread/ERROR]: [shop] Cannot save
    at Shop.save(Shop.java:7)
    db-password=abc
[11:32:00] [Server thread/WARN]: Can't keep up! 51 ms behind
[12:00:00] [User Authenticator #1/INFO]: Steve[/198.51.100.7:5] logged in
";
    const WANTED: Wanted<'_> = Wanted {
        level: Level::Trace,
        since: None,
        until: None,
        plugin: None,
        text: None,
        limit: 100,
        bytes: 100_000,
        before: None,
        sees_chat: true,
        sees_comings: true,
    };

    /// A server two hours ahead of UTC that has written its last line at 10:00:02 UTC.
    fn found(log: &str, wanted: Wanted<'_>) -> Found {
        let written = time::parse("2026-12-25T10:00:02Z").unwrap();
        let mut hide = Hide::new(false);
        let length = log.len() as u64;
        let is_player = |name: &str| ["Ann", "Steve"].contains(&name);
        read(
            Cursor::new(log),
            length,
            written,
            &wanted,
            &mut hide,
            &is_player,
        )
        .unwrap()
        .unwrap()
    }

    fn texts(found: &Found) -> Vec<&str> {
        let texts = found.entries.iter().map(|entry| entry.text.as_str());
        texts.collect()
    }

    #[test]
    fn a_live_line_is_no_chat_and_knows_its_plugin() {
        let heard = |plugin, text| live(plugin, text, &|name| name == "Ann");
        assert_eq!(heard("", "<Ann> hello"), None);
        assert_eq!(heard("chat", "[VIP] Ann: hello"), None);
        let line = heard("openbukkit", "[Shop] Cannot save: disk full").unwrap();
        assert_eq!(
            (line.plugin.as_deref(), line.text.as_str()),
            (Some("Shop"), "Cannot save: disk full")
        );
        assert!(heard("", "Ann left the game").unwrap().is_coming);
        // What an agent wants stands on the console for the person who is asked.
        let asked = "[soulmcp] The agent a waits for you: Set 5 (shop.set)";
        assert!(!heard("", asked).unwrap().text.contains("Set 5"));
        let typed = heard("", "[soulmcp] a issued server command: /msg Ann secret").unwrap();
        let shown = Hide::new(false).text(&typed.text);
        assert!(
            shown.contains("/msg") && !shown.contains("secret"),
            "{shown}"
        );
    }

    #[test]
    fn the_newest_comes_first_and_repeats_are_counted() {
        let found = found(LOG, WANTED);
        assert_eq!(
            texts(&found),
            [
                "Steve[/<address 1>] logged in",
                "Can't keep up! 51 ms behind",
                "Cannot save\n    at Shop.save(Shop.java:7)\n    db-password=<hidden>",
                "Loaded 12 goods",
                "Starting",
            ]
        );
        let (slow, error) = (&found.entries[1], &found.entries[2]);
        assert_eq!((slow.times, slow.level), (2, Level::Warn));
        assert_eq!(time::text(slow.at), "2026-12-25T09:32:00Z");
        assert_eq!(time::text(slow.first), "2026-12-25T09:30:00Z");
        assert_eq!(error.plugin.as_deref(), Some("shop"));
        let begins = found.begins.map(time::text);
        assert_eq!(begins.as_deref(), Some("2026-12-25T09:00:00Z"));
        assert_eq!((found.next, found.plugins.len()), (None, 0));
    }

    #[test]
    fn only_what_is_wanted_is_told() {
        let is_told = |wanted, expected: &[&str]| {
            let found = found(LOG, wanted);
            let starts: Vec<_> = texts(&found)
                .iter()
                .map(|text| text.split(' ').next().unwrap())
                .collect();
            assert_eq!(starts, expected);
        };
        let level = Level::Error;
        is_told(Wanted { level, ..WANTED }, &["Cannot"]);
        let level = Level::Warn;
        is_told(Wanted { level, ..WANTED }, &["Can't", "Cannot"]);
        let plugin = Some("SHOP");
        is_told(Wanted { plugin, ..WANTED }, &["Cannot", "Loaded"]);
        let text = Some("SHOP.java");
        is_told(Wanted { text, ..WANTED }, &["Cannot"]);
        // What is hidden cannot be guessed by looking for it.
        let text = Some("abc");
        is_told(Wanted { text, ..WANTED }, &[]);
        let time = |text| time::parse(text);
        let since = time("2026-12-25T09:31:00Z");
        let late = ["Steve[/<address", "Can't", "Cannot"];
        is_told(Wanted { since, ..WANTED }, &late);
        let until = time("2026-12-25T09:01:00Z");
        is_told(Wanted { until, ..WANTED }, &["Loaded", "Starting"]);
        let plugin = Some("shops");
        assert_eq!(found(LOG, Wanted { plugin, ..WANTED }).plugins, ["shop"]);
    }

    #[test]
    fn the_chat_needs_its_right() {
        let log = "\
[11:00:00] [Server thread/INFO]: [Not Secure] <Ann> one
[11:00:01] [Server thread/INFO]: [Ann] two
[11:00:02] [Server thread/INFO]: [shop] three
[11:00:03] [Server thread/INFO]: Steve lost connection: four
";
        let sees_chat = false;
        assert_eq!(found(log, WANTED).entries.len(), 4);
        let shown = found(
            log,
            Wanted {
                sees_chat,
                ..WANTED
            },
        );
        assert_eq!(texts(&shown), ["Steve lost connection: four", "three"]);
        let text = Some("one");
        let wanted = Wanted {
            text,
            sees_chat,
            ..WANTED
        };
        assert_eq!(found(log, wanted).entries, []);
    }

    #[test]
    fn nothing_tells_when_somebody_came_without_the_right() {
        let line = |second: u32, text: &str| format!("[11:00:{second:02}] [main/INFO]: {text}\n");
        let came = |second| line(second, "Ann[127.0.0.1:5] logged in with entity id 7");
        let left = |second| line(second, "Ann lost connection: Disconnected");
        let around = [line(1, "a"), line(3, "b"), line(5, "c")];
        let [a, b, c] = &around;
        let early = [came(0), left(0), a.clone(), b.clone(), c.clone()].concat();
        let late = [
            a.clone(),
            b.clone(),
            came(4),
            left(4),
            c.clone(),
            came(6),
            left(6),
        ]
        .concat();
        let sees_comings = false;
        let day = Some("2026-12-25T00:00:00Z".to_owned());
        for limit in 1..5 {
            let wanted = Wanted {
                limit,
                sees_comings,
                ..WANTED
            };
            let (early, late) = (found(&early, wanted), found(&late, wanted));
            let known = |found: &Found| -> Vec<_> {
                let entries = found.entries.iter();
                entries
                    .map(|entry| (entry.text.clone(), entry.at))
                    .collect()
            };
            assert_eq!(known(&early)[..limit.min(3)], known(&late)[..limit.min(3)]);
            for found in [&early, &late] {
                let days: Vec<_> = found.entries.iter().filter(|entry| entry.is_day).collect();
                assert_eq!(
                    (days.len(), found.more_comings > 0),
                    (limit.min(2), limit < 2)
                );
                assert!(days.iter().all(|entry| Some(time::text(entry.at)) == day));
                assert!(
                    found
                        .entries
                        .ends_with(&days.into_iter().cloned().collect::<Vec<_>>())
                );
            }
        }
        // Neither a time nor a page narrows it down.
        let since = time::parse("2026-12-25T09:00:02Z");
        let before = Some(late.len() as u64);
        for wanted in [Wanted { since, ..WANTED }, Wanted { before, ..WANTED }] {
            let found = found(
                &late,
                Wanted {
                    sees_comings,
                    ..wanted
                },
            );
            assert!(!found.entries.iter().any(|entry| entry.text.contains("Ann")));
        }
        assert!(
            found(&late, WANTED)
                .entries
                .iter()
                .all(|entry| !entry.is_day)
        );
    }

    #[test]
    fn pages_leave_nothing_out() {
        // Longer than what is read at once, with a line across each edge.
        let line = |number: usize| {
            let letters: String = format!("{number:05}")
                .bytes()
                .map(|digit| char::from(digit - b'0' + b'a'))
                .collect();
            format!("[10:00:00] [main/INFO]: {letters}{}\n", "é".repeat(90))
        };
        let log: String = (0..1000).map(line).collect();
        let whole = found(
            &log,
            Wanted {
                limit: 2000,
                bytes: usize::MAX,
                ..WANTED
            },
        );
        assert_eq!((whole.entries.len(), whole.next), (1000, None));
        let (mut before, mut all) = (None, Vec::new());
        loop {
            let page = found(
                &log,
                Wanted {
                    limit: 77,
                    before,
                    ..WANTED
                },
            );
            assert!(page.entries.len() <= 77);
            all.extend(page.entries);
            before = page.next;
            if before.is_none() {
                break;
            }
        }
        assert_eq!(all, whole.entries);
        let bytes = 1;
        assert_eq!(found(&log, Wanted { bytes, ..WANTED }).entries.len(), 1);
    }

    #[test]
    fn a_new_file_is_not_mixed_with_the_old_one() {
        let mut hide = Hide::new(false);
        for before in [3, LOG.len() as u64 + 1] {
            let wanted = Wanted {
                before: Some(before),
                ..WANTED
            };
            let length = LOG.len() as u64;
            let answer = read(Cursor::new(LOG), length, 0, &wanted, &mut hide, &|_| false);
            assert_eq!(answer.unwrap(), None);
        }
        assert_eq!(found("", WANTED), Found::default());
    }

    #[test]
    fn very_much_without_an_end_is_not_read_at_once() {
        let log = format!("{LOG}{}\n{LOG}", "x".repeat(5_000_000));
        let first = found(&log, WANTED);
        assert_eq!(first.entries.len(), 5);
        let before = first.next;
        let second = found(&log, Wanted { before, ..WANTED });
        assert_eq!(second.entries.len(), 0);
        let before = second.next;
        assert_eq!(found(&log, Wanted { before, ..WANTED }).entries.len(), 5);
    }
}
