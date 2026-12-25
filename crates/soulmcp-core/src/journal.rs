//! The log of what agents do: `log/<day>.jsonl`, a line for each call.

use std::collections::BTreeMap;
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
/// How much of a day is read at most, from its end.
const MOST_BYTES: u64 = 2_000_000;
/// Letters of a value in a line. Of longer ones the beginning, the length and the hash are kept.
const MOST_LETTERS: usize = 500;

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
    /// What it was given. Secrets are blanked and long texts shortened when it is written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<&'a Value>,
    /// The number of the job, if it is one: long work, or a question to a person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<u64>,
    /// What the job does, as its agent and people are told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<&'a str>,
    /// The number with which it can be taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<u64>,
    /// The person who has answered it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<&'a str>,
    /// Milliseconds it has taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u128>,
    /// Why it was refused or has failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'a str>,
}

#[derive(Debug)]
struct Open {
    day: u64,
    file: File,
}

/// Writes the log. Everything here touches files and belongs beside the ticks.
#[derive(Debug)]
pub struct Journal {
    folder: PathBuf,
    open: Mutex<Option<Open>>,
}

impl Journal {
    /// The log below the folder of the plugin. Nothing is made before the first line.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.join(FOLDER),
            open: Mutex::default(),
        }
    }

    /// Writes a line and answers its text. When this returns, the system has it: it survives a
    /// crash of the server.
    pub fn write(&self, line: &Line<'_>, now: u64, settings: &Log) -> io::Result<String> {
        let input = line.input.map(|input| shown(input, ""));
        let line = Line {
            input: input.as_ref(),
            ..line.clone()
        };
        let mut value = serde_json::to_value(&line)?;
        value["time"] = time::text(now).into();
        let text = value.to_string();
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let day = now / DAY;
        let is_other = open.as_ref().is_none_or(|open| open.day != day);
        if is_other {
            fs::create_dir_all(&self.folder)?;
            self.tidy(day, settings);
            let name = time::text(day * DAY);
            let name = name.split('T').next().unwrap_or_default();
            let mut options = OpenOptions::new();
            options.append(true).create(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let file = options.open(self.folder.join(format!("{name}.jsonl")))?;
            *open = Some(Open { day, file });
        }
        if let Some(open) = open.as_mut() {
            open.file.write_all(format!("{text}\n").as_bytes())?;
        }
        Ok(text)
    }

    /// The highest number of a job there was, and the last line of each job that has not ended. Looks
    /// only at the last days, and at none before the day a job ended or began.
    pub fn jobs(&self) -> (u64, Vec<Value>) {
        const DAYS: usize = 7;
        let (mut last, mut jobs) = (0, BTreeMap::<u64, Option<Value>>::new());
        let days = self.days();
        let mut is_last = false;
        for (_, _, path) in days.iter().rev().take(DAYS) {
            for line in end_of(path).unwrap_or_default().lines().rev() {
                let Ok(line) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                let Some(number) = line["job"].as_u64() else {
                    continue;
                };
                last = last.max(number);
                if matches!(
                    line["what"].as_str(),
                    Some("asks" | "begins" | "interrupted")
                ) {
                    jobs.entry(number).or_insert(Some(line));
                } else {
                    jobs.insert(number, None);
                }
            }
            // Work can go on past midnight.
            if is_last {
                break;
            }
            is_last = last > 0;
        }
        (last, jobs.into_values().flatten().collect())
    }

    /// The last lines, the newest first, all or those of a key by its name.
    pub fn last(&self, key: Option<&str>, count: usize) -> Vec<Value> {
        let mut lines = Vec::new();
        for (_, _, path) in self.days().into_iter().rev() {
            // A day that cannot be read is left out; its file says more than we could.
            let day = end_of(&path).unwrap_or_default();
            let entries = day
                .lines()
                .rev()
                .filter_map(|line| serde_json::from_str(line).ok());
            let is_asked = |line: &Value| key.is_none_or(|key| line["key"] == key);
            lines.extend(entries.filter(is_asked).take(count - lines.len()));
            if lines.len() == count {
                break;
            }
        }
        lines
    }

    /// The days there are with the size and place of each, the oldest first.
    fn days(&self) -> Vec<(u64, u64, PathBuf)> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let day = |file: fs::DirEntry| {
            let name = file.file_name().into_string().ok()?;
            let day = time::parse(name.strip_suffix(".jsonl")?)? / DAY;
            Some((day, file.metadata().ok()?.len(), file.path()))
        };
        let mut days: Vec<_> = files.filter_map(day).collect();
        days.sort_unstable();
        days
    }

    /// Deletes what is too old, and the oldest while all is too much.
    fn tidy(&self, today: u64, settings: &Log) {
        let days = self.days();
        let mut size: u64 = days.iter().map(|(_, size, _)| size).sum();
        for (day, own, path) in days {
            let is_old = day + u64::from(settings.days) <= today;
            if (is_old || size > settings.size_mb * 1_000_000) && fs::remove_file(path).is_ok() {
                size -= own;
            }
        }
    }
}

/// The end of a file, from the beginning of a line on.
fn end_of(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(MOST_BYTES);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(MOST_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(match text.split_once('\n') {
        Some((_, whole)) if from > 0 => whole.to_owned(),
        _ => text,
    })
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

/// A value for people and the log: without secrets, long texts shortened.
pub fn shown(value: &Value, name: &str) -> Value {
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

    fn line(input: &Value) -> Line<'_> {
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
            person: None,
            ms: None,
            why: None,
        }
    }

    #[test]
    fn lines_hold_no_secrets_and_no_long_texts() {
        let folder = folder("journal-lines");
        let journal = Journal::new(&folder);
        let input = json!({
            "text": "é".repeat(501), "a": [{ "db-password": "abc" }], "token": ["x"], "monkey": 1,
        });
        let text = journal.write(&line(&input), 0, &Log::default()).unwrap();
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
        let input = json!({});
        for number in 0..6 {
            let mut line = line(&input);
            line.key = if number % 2 == 0 { "even" } else { "odd" };
            line.job = Some(number);
            journal
                .write(&line, number * DAY / 2, &Log::default())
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
        let input = json!({ "text": "a".repeat(400) });
        let settings = Log {
            days: 3,
            ..Log::default()
        };
        for day in 0..6 {
            journal.write(&line(&input), day * DAY, &settings).unwrap();
        }
        fs::write(folder.join("log/note.txt"), "mine").unwrap();
        journal.write(&line(&input), 6 * DAY, &settings).unwrap();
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
}
