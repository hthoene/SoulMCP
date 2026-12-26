//! The log of what agents do: `log/<day>.jsonl`, a line for each call.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use serde_json::{Value, json};

use crate::hide::is_secret;
use crate::key::{hash, hex};
use crate::settings::Log;
use crate::time;

const FOLDER: &str = "log";
const DAY: u64 = 24 * 3600;
/// The highest number of a job there was. A number a person has once answered never means another
/// question, even if the lines about it are gone.
const LAST_JOB: &str = "last-job";
/// How large a file gets at most, and which share of everything. Then the next one begins, so that
/// the oldest can go.
const FILE_BYTES: u64 = 20_000_000;
const FILES: u64 = 20;
/// How much is read at once, from the end.
const BLOCK: u64 = 256 * 1024;
/// How much is searched at most for the last lines of a key, and for what was cut off.
const MOST_SEARCHED: u64 = 256_000_000;
const MOST_CAUGHT_UP: u64 = 64_000_000;
/// Letters of a value in a line. Of longer ones the beginning, the length and the hash are kept.
const MOST_LETTERS: usize = 500;
/// Bytes of a whole input in a line, and of one that was refused: nobody shall fill the log or hide
/// something in it.
const MOST_INPUT: usize = 4000;
const MOST_BRIEF: usize = 1000;
/// Bytes in a line of what a call does, which people have read, and of why it has not run, which
/// often repeats what the agent has given.
const MOST_ABOUT: usize = 2000;
const MOST_WHY: usize = 300;
/// The same in a short line.
const MOST_SHORT: usize = 60;

/// What became of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum What {
    /// It is about to run; written before, so that a crash hides nothing.
    Begins,
    /// It has run.
    Done,
    /// It has not run.
    Refused,
    /// It has run, or may have, and something was wrong.
    Failed,
    /// It was cut off when SoulMCP stopped, and its agent does not know yet.
    Interrupted,
    /// A person is asked.
    Asks,
    /// A person has agreed.
    Agreed,
    /// A person has said no, or nobody has answered.
    Declined,
    /// A person has changed what the key may do.
    Changed,
}

/// A line of the log.
#[derive(Clone, Debug, Serialize)]
pub struct Line<'a> {
    /// What became of it.
    pub what: What,
    /// The name of the key.
    pub key: &'a str,
    /// Its id.
    pub id: &'a str,
    /// Where the agent is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<IpAddr>,
    /// The function by its full name, or what the agent has called it.
    pub function: &'a str,
    /// What it was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<&'a Shown>,
    /// The number of the job, if it is one: long work, or a question to a person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<u64>,
    /// What the job does, as its agent and people are told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'a str>,
    /// The number with which it can be taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<u64>,
    /// The player it was done for.
    #[serde(rename = "for", skip_serializing_if = "Option::is_none")]
    pub player: Option<&'a str>,
    /// The person who has answered it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<&'a str>,
    /// Milliseconds it has taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u128>,
    /// Why it was refused or has failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'a str>,
    /// The locks that are lifted for the key. The gate fills it in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lifted: Vec<&'static str>,
}

impl<'a> Line<'a> {
    /// A line about a function and a key with this name and id, and nothing beside.
    pub const fn new(what: What, (key, id): (&'a str, &'a str), function: &'a str) -> Self {
        Self {
            what,
            key,
            id,
            from: None,
            function,
            input: None,
            job: None,
            about: None,
            undo: None,
            player: None,
            person: None,
            ms: None,
            why: None,
            lifted: Vec::new(),
        }
    }
}

/// An input as people and the log see it: without secrets, and never longer than a line should be.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Shown {
    value: Value,
    #[serde(skip)]
    is_cut: bool,
}

impl Shown {
    /// The form of what an agent has given.
    pub fn of(input: &Value) -> Self {
        let value = shown(input, "");
        let own = Self {
            value,
            is_cut: false,
        };
        own.within(MOST_INPUT, || whole(input, "").to_string())
    }

    /// The same for a call that has not run, of which the beginning is enough.
    #[must_use]
    pub fn brief(self) -> Self {
        let whole = self.value.to_string();
        self.within(MOST_BRIEF, || whole)
    }

    /// Only what tells it from others: the length and the hash.
    fn short(&self) -> Self {
        let text = self.value.to_string();
        let mut value = json!({ "bytes": text.len(), "sha256": hex(&hash(&text)) });
        if self.is_cut {
            // Those of the whole.
            for name in ["bytes", "sha256"] {
                value[name] = self.value[name].clone();
            }
        }
        Self {
            value,
            is_cut: true,
        }
    }

    /// As it is, or if it is too long the beginning, the length and the hash of the whole.
    fn within(self, most: usize, whole: impl FnOnce() -> String) -> Self {
        let text = self.value.to_string();
        if self.is_cut || text.len() <= most {
            return self;
        }
        let whole = whole();
        let start = shortened(&text, MOST_LETTERS);
        let value = json!({ "start": start, "bytes": whole.len(), "sha256": hex(&hash(&whole)) });
        Self {
            value,
            is_cut: true,
        }
    }

    /// Its value.
    pub const fn value(&self) -> &Value {
        &self.value
    }
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(f)
    }
}

#[derive(Debug)]
struct Open {
    day: u64,
    size: u64,
    file: File,
}

/// A file of the log, the older first.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Part {
    day: u64,
    /// `2026-12-25.jsonl` is the first one of its day, `2026-12-25.2.jsonl` the second one.
    number: u32,
    size: u64,
    path: PathBuf,
}

/// Writes the log. Everything here touches files and belongs beside the ticks.
#[derive(Debug)]
pub struct Journal {
    folder: PathBuf,
    open: Mutex<Option<Open>>,
    /// The bytes each key has written on that day.
    written: Mutex<(u64, BTreeMap<String, u64>)>,
    last_job: Mutex<u64>,
}

impl Journal {
    /// The log below the folder of the plugin. Nothing is made before the first line.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.join(FOLDER),
            open: Mutex::default(),
            written: Mutex::default(),
            last_job: Mutex::default(),
        }
    }

    /// Writes a line and answers its text. When this returns, the system has it: it survives a
    /// crash of the server. Once its key has written `most` bytes on this day, 0 for any number,
    /// the line is a short one: nobody shall push out what the others have done.
    pub fn write(
        &self,
        line: &Line<'_>,
        now: u64,
        settings: &Log,
        most: u64,
    ) -> io::Result<String> {
        let day = now / DAY;
        let is_short = most > 0 && self.written(line.id, day, 0) >= most;
        let mosts = if is_short {
            [MOST_SHORT; 2]
        } else {
            [MOST_ABOUT, MOST_WHY]
        };
        let about = line.about.map(|text| shortened(text, mosts[0]));
        let why = line.why.map(|text| shortened(text, mosts[1]));
        let input = line.input.filter(|_| is_short).map(Shown::short);
        let line = Line {
            input: input.as_ref().or(line.input),
            about: about.as_deref(),
            why: why.as_deref(),
            ..line.clone()
        };
        let mut value = serde_json::to_value(&line)?;
        value["time"] = time::text(now).into();
        let text = value.to_string();
        let written = format!("{text}\n");
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let is_full = |open: &Open| open.day != day || open.size >= most_of_a_file(settings);
        if open.as_ref().is_none_or(is_full) {
            *open = Some(self.next(day, settings)?);
        }
        if let Some(open) = open.as_mut() {
            open.file.write_all(written.as_bytes())?;
            open.size += written.len() as u64;
        }
        drop(open);
        self.written(line.id, day, written.len() as u64);
        Ok(text)
    }

    /// How much a key has written on this day, with so much more. What people do counts for nobody.
    fn written(&self, id: &str, day: u64, more: u64) -> u64 {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if written.0 != day {
            *written = (day, BTreeMap::new());
        }
        if id.is_empty() {
            return 0;
        }
        let bytes = written.1.entry(id.to_owned()).or_default();
        *bytes += more;
        *bytes
    }

    /// The file for the next lines: the last one of the day while it has room, or else a new one.
    fn next(&self, day: u64, settings: &Log) -> io::Result<Open> {
        fs::create_dir_all(&self.folder)?;
        self.tidy(day, settings);
        let last = self.parts().pop().filter(|part| part.day == day);
        let number = match last {
            Some(part) if part.size < most_of_a_file(settings) => part.number,
            Some(part) => part.number + 1,
            None => 1,
        };
        let name = time::text(day * DAY);
        let name = name.split('T').next().unwrap_or_default();
        let name = match number {
            1 => format!("{name}.jsonl"),
            number => format!("{name}.{number}.jsonl"),
        };
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.folder.join(name))?;
        let size = file.metadata()?.len();
        Ok(Open { day, size, file })
    }

    /// Remembers the number of a job, so that it is never given again.
    pub fn numbered(&self, job: u64) {
        let mut last = self.last_job.lock().unwrap_or_else(PoisonError::into_inner);
        if job > *last {
            *last = job;
            // Without it the lines of the log still say it, unless they are gone.
            let _ = fs::create_dir_all(&self.folder)
                .and_then(|()| fs::write(self.folder.join(LAST_JOB), job.to_string()));
        }
    }

    /// The highest number of a job there was, and the last line of each job that has not ended. Looks
    /// only at the last days.
    pub fn jobs(&self) -> (u64, Vec<Value>) {
        const DAYS: u64 = 7;
        let last = fs::read_to_string(self.folder.join(LAST_JOB)).ok();
        let mut last = last.and_then(|last| last.trim().parse().ok()).unwrap_or(0);
        let mut jobs = BTreeMap::<u64, Option<Value>>::new();
        let mut parts = self.parts();
        let newest = parts.last().map_or(0, |part| part.day);
        parts.retain(|part| part.day + DAYS > newest);
        search(&parts, "\"job\":", MOST_CAUGHT_UP, |line| {
            if let Some(number) = line["job"].as_u64() {
                last = last.max(number);
                let what = line["what"].as_str();
                let is_open = matches!(what, Some("asks" | "begins" | "interrupted"));
                jobs.entry(number).or_insert(is_open.then_some(line));
            }
            true
        });
        (last, jobs.into_values().flatten().collect())
    }

    /// The last lines, the newest first, all or those of a key by its name.
    pub fn last(&self, key: Option<&str>, count: usize) -> Vec<Value> {
        let mut lines = Vec::new();
        let part = key.map(|key| format!("\"key\":{}", Value::from(key)));
        search(
            &self.parts(),
            &part.unwrap_or_default(),
            MOST_SEARCHED,
            |line| {
                if key.is_none_or(|key| line["key"] == key) {
                    lines.push(line);
                }
                lines.len() < count
            },
        );
        lines
    }

    /// The files there are, the oldest first.
    fn parts(&self) -> Vec<Part> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let part = |file: fs::DirEntry| {
            let name = file.file_name().into_string().ok()?;
            let name = name.strip_suffix(".jsonl")?;
            let (day, number) = match name.split_once('.') {
                Some((day, number)) => (day, number.parse().ok()?),
                None => (name, 1),
            };
            Some(Part {
                day: time::parse(day)? / DAY,
                number,
                size: file.metadata().ok()?.len(),
                path: file.path(),
            })
        };
        let mut parts: Vec<_> = files.filter_map(part).collect();
        parts.sort_unstable();
        parts
    }

    /// Deletes what is too old, and the oldest while there is no room for another whole file.
    fn tidy(&self, today: u64, settings: &Log) {
        let parts = self.parts();
        let most = settings.size_mb * 1_000_000 - most_of_a_file(settings);
        let mut size: u64 = parts.iter().map(|part| part.size).sum();
        for part in parts {
            let is_old = part.day + u64::from(settings.days) <= today;
            if (is_old || size > most) && fs::remove_file(part.path).is_ok() {
                size -= part.size;
            }
        }
    }
}

fn most_of_a_file(settings: &Log) -> u64 {
    (settings.size_mb * 1_000_000 / FILES).min(FILE_BYTES)
}

/// The beginning of a text that takes at most so many bytes in a line, where some letters take more
/// than they have.
fn shortened(text: &str, most: usize) -> Cow<'_, str> {
    let mut bytes = 0;
    let end = text.char_indices().find(|(_, letter)| {
        bytes += match letter {
            '"' | '\\' => 2,
            letter if letter.is_control() => 6,
            letter => letter.len_utf8(),
        };
        bytes > most
    });
    match end {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or_default()).into(),
        None => text.into(),
    }
}

/// Shows the lines that have `part` in them, the newest first, until `see` has enough or `most` bytes
/// are read. A file that cannot be read is left out; it says more than we could.
fn search(parts: &[Part], part: &str, most: u64, mut see: impl FnMut(Value) -> bool) {
    let mut left = most;
    let mut see = |line: &str| {
        let line = line.contains(part).then(|| serde_json::from_str(line).ok());
        line.flatten().is_none_or(&mut see)
    };
    for file in parts.iter().rev() {
        if !read_back(&file.path, &mut left, &mut see).unwrap_or(true) {
            break;
        }
    }
}

/// Reads a file line by line from its end. Whether there is a wish for more.
fn read_back(path: &Path, left: &mut u64, see: &mut impl FnMut(&str) -> bool) -> io::Result<bool> {
    let mut file = File::open(path)?;
    let mut end = file.metadata()?.len();
    // The end of a line that begins before what was read.
    let mut rest = Vec::new();
    while end > 0 {
        if *left == 0 {
            return Ok(false);
        }
        let from = end.saturating_sub(BLOCK);
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        (&file).take(end - from).read_to_end(&mut bytes)?;
        bytes.append(&mut rest);
        let whole = match bytes.iter().position(|byte| *byte == b'\n') {
            _ if from == 0 => 0,
            Some(at) => at + 1,
            None => bytes.len(),
        };
        for line in String::from_utf8_lossy(&bytes[whole..]).lines().rev() {
            if !see(line) {
                return Ok(false);
            }
        }
        bytes.truncate(whole);
        rest = bytes;
        *left = left.saturating_sub(end - from);
        end = from;
    }
    Ok(true)
}

/// A value for people who want to see all of it: only without secrets.
pub fn whole(value: &Value, name: &str) -> Value {
    match value {
        Value::Null => Value::Null,
        _ if is_secret(name) => "<hidden>".into(),
        Value::Array(all) => all.iter().map(|one| whole(one, name)).collect(),
        Value::Object(all) => {
            let whole = |(name, one): (&String, _)| (name.clone(), self::whole(one, name));
            Value::Object(all.iter().map(whole).collect())
        }
        other => other.clone(),
    }
}

/// A value without secrets, long texts and lists shortened.
fn shown(value: &Value, name: &str) -> Value {
    match value {
        Value::Null => Value::Null,
        _ if is_secret(name) => "<hidden>".into(),
        Value::String(text) if text.chars().count() > MOST_LETTERS => {
            let start: String = text.chars().take(MOST_LETTERS).collect();
            let sha256 = hex(&hash(text));
            json!({ "start": start, "letters": text.chars().count(), "sha256": sha256 })
        }
        Value::Array(all) => {
            let shown = |one| self::shown(one, name);
            let mut some: Vec<_> = all.iter().take(MOST_LETTERS).map(shown).collect();
            if all.len() > some.len() {
                some.push(format!("… {} more", all.len() - some.len()).into());
            }
            some.into()
        }
        Value::Object(all) => {
            let shown = |(name, one): (&String, _)| (name.clone(), self::shown(one, name));
            Value::Object(all.iter().map(shown).collect())
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    fn line(input: &Shown) -> Line<'_> {
        Line {
            what: What::Begins,
            key: "helper",
            id: "k1",
            from: Some([127, 0, 0, 1].into()),
            function: "files.write",
            input: Some(input),
            job: None,
            about: None,
            undo: None,
            player: None,
            person: None,
            ms: None,
            why: None,
            lifted: Vec::new(),
        }
    }

    #[test]
    fn lines_hold_no_secrets_and_no_long_texts() {
        let folder = folder("journal-lines");
        let journal = Journal::new(&folder);
        let input = Shown::of(&json!({
            "text": "é".repeat(501), "a": [{ "db-password": "abc" }], "token": ["x"], "monkey": 1,
        }));
        let text = journal.write(&line(&input), 0, &Log::default(), 0).unwrap();
        let read: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(read["input"]["a"][0]["db-password"], "<hidden>");
        assert_eq!(read["input"]["token"], "<hidden>");
        assert_eq!(read["input"]["monkey"], 1);
        assert_eq!(read["input"]["text"]["letters"], 501);
        assert_eq!(
            (&read["time"], &read["what"]),
            (&"1970-01-01T00:00:00Z".into(), &"begins".into())
        );
        let kept = fs::read_to_string(folder.join("log/1970-01-01.jsonl")).unwrap();
        assert_eq!(kept, format!("{text}\n"));
    }

    #[test]
    fn the_last_lines_come_first() {
        let folder = folder("journal-last");
        let journal = Journal::new(&folder);
        assert_eq!(journal.last(None, 5), [] as [Value; 0]);
        let input = Shown::of(&json!({}));
        for number in 0..6 {
            let mut line = line(&input);
            line.key = if number % 2 == 0 { "even" } else { "odd" };
            line.job = Some(number);
            journal
                .write(&line, number * DAY / 2, &Log::default(), 0)
                .unwrap();
        }
        fs::write(folder.join("log/1970-01-04.jsonl"), "{ damaged\n").unwrap();
        let numbers = |key, count| -> Vec<_> {
            let lines = journal.last(key, count).into_iter();
            lines.map(|line| line["job"].as_u64().unwrap()).collect()
        };
        assert_eq!(numbers(None, 3), [5, 4, 3]);
        assert_eq!(numbers(Some("odd"), 9), [5, 3, 1]);
    }

    #[test]
    fn old_days_go() {
        let folder = folder("journal-days");
        let journal = Journal::new(&folder);
        let input = Shown::of(&json!({ "text": "a".repeat(400) }));
        let settings = Log {
            days: 3,
            ..Log::default()
        };
        for day in 0..6 {
            journal
                .write(&line(&input), day * DAY, &settings, 0)
                .unwrap();
        }
        fs::write(folder.join("log/note.txt"), "mine").unwrap();
        journal.write(&line(&input), 6 * DAY, &settings, 0).unwrap();
        let files = fs::read_dir(folder.join("log")).unwrap().flatten();
        let mut names: Vec<_> = files
            .map(|file| file.file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "1970-01-05.jsonl",
                "1970-01-06.jsonl",
                "1970-01-07.jsonl",
                "note.txt"
            ]
        );
    }

    #[test]
    fn nobody_fills_it_or_hides_something_in_it() {
        let folder = folder("journal-flood");
        let journal = Journal::new(&folder);
        let settings = Log {
            size_mb: 1,
            ..Log::default()
        };
        let small = Shown::of(&json!({}));
        let quiet = Line {
            key: "quiet",
            job: Some(7),
            ..line(&small)
        };
        journal.write(&quiet, 0, &settings, 0).unwrap();
        journal.numbered(7);
        // Many fields and nested lists, which are not shortened one by one.
        let fields = (0..9000).map(|n| (format!("k{n}"), json!(vec![["\"key\":\"quiet\""; 9]; 9])));
        let large = Shown::of(&Value::Object(fields.collect()));
        assert!(
            large.to_string().len() < 2000 && large.value()["bytes"].as_u64() > Some(1_000_000)
        );
        let sentence = "x".repeat(9000);
        let loud = Line {
            about: Some(&sentence),
            why: Some(&sentence),
            ..line(&large)
        };
        let size = || -> u64 { journal.parts().iter().map(|part| part.size).sum() };
        for _ in 0..200 {
            journal.write(&loud, 0, &settings, 0).unwrap();
        }
        // It lies more than one block and several files back.
        assert!(size() > 2 * BLOCK && journal.parts().len() > 5);
        assert_eq!(journal.last(Some("quiet"), 5).len(), 1);
        assert_eq!(journal.last(Some("helper"), 199).len(), 199);
        assert_eq!(journal.jobs().1.len(), 1);
        for _ in 0..500 {
            journal.write(&loud, 0, &settings, 0).unwrap();
            assert!(size() <= 1_000_000);
        }
        // Even now no number comes twice.
        assert_eq!(Journal::new(&folder).jobs(), (7, vec![]));
    }

    #[test]
    fn an_input_that_is_too_long_keeps_its_beginning_and_a_hash_without_secrets() {
        let input = |secret: &str| json!({ "a": vec!["a longer name"; 700], "password": secret });
        let shown = Shown::of(&input("x"));
        assert_eq!(shown, Shown::of(&input("y")));
        let start = shown.value()["start"].as_str().unwrap();
        assert!(
            (300..=MOST_LETTERS + 3).contains(&start.len()) && shown.value()["sha256"].is_string()
        );
        assert_eq!(shown.clone().brief(), shown);
        let refused = Shown::of(&json!({ "a": vec!["name"; 200] }));
        assert!(refused.value()["a"].is_array() && refused.brief().value()["start"].is_string());
    }

    #[test]
    fn a_line_is_measured_in_bytes_and_gets_short_after_the_share_of_a_day() {
        let folder = folder("journal-share");
        let journal = Journal::new(&folder);
        // A name that does not exist stands in the input and in the reason.
        let name = "\u{1f600}".repeat(3000);
        let input = Shown::of(&json!({ "player": name })).brief();
        let why = format!("There is no player {name}.");
        let loud = Line {
            why: Some(&why),
            job: Some(4),
            ..line(&input)
        };
        let write = |line: &Line<'_>, now, most| {
            let text = journal.write(line, now, &Log::default(), most);
            text.unwrap()
        };
        let most = 20_000;
        let lengths: Vec<_> = (0..100).map(|_| write(&loud, 0, most).len()).collect();
        assert!(lengths[0] < 2000, "{}", lengths[0]);
        assert!(lengths[99] < 400, "{}", lengths[99]);
        let short: Value = serde_json::from_str(&write(&loud, 0, most)).unwrap();
        assert_eq!(short["input"]["sha256"], input.value()["sha256"]);
        assert_eq!(
            (&short["job"], &short["what"]),
            (&4.into(), &"begins".into())
        );
        // The others have a share of their own, and so has the next day.
        assert!(
            write(
                &Line {
                    id: "k2",
                    ..loud.clone()
                },
                0,
                most
            )
            .len()
                > 1000
        );
        assert!(write(&loud, DAY, most).len() > 1000);
        assert!((0..100).all(|_| write(&loud, DAY, 0).len() > 1000));
        assert_eq!(shortened("a\"\u{7}b", 8), "a\"…");
        assert_eq!(shortened("a\"\u{7}b", 10), "a\"\u{7}b");
    }
}
