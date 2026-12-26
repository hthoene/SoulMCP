//! The keys of all agents, `keys.toml`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use soulkit::files::Problem;
use soulkit::message::{Message, Text};

use crate::area::Area;
use crate::key::{Confirm, Hash, Held, Key, Listing, OwnLimits, from_hex, hex};
use crate::lock::{LOCKS, Lock};
use crate::net::Net;
use crate::node::Entry;
use crate::settings::CONFIRMS;
use crate::time;

/// The name of the file.
pub const FILE: &str = "keys.toml";
/// Keys there can be. A bound for the file, far above what anybody needs.
pub const MOST_KEYS: usize = 1000;

const ABOUT: &str = "\
# The keys of agents, each with what it may do. The secrets are not in here, only their hashes.
# /soulmcp key changes this file; comments of your own are lost then. After a change by hand:
# /soulmcp reload.
#
#   name      what the agent is called
#   level     none, look, moderate, build, operate, full, or one from config.toml
#   rights    more or less than the level: [\"players.*\", \"-players.kick\", \"soulmcp.see.private\"]
#   worlds    the only worlds it may touch: [\"creative\", \"event_*\"]
#   area      the only place it may build in, both corners included:
#             { world = \"creative\", from = [0, 60, 0], to = [200, 120, 200] }
#   only      the only functions it may have, for keys made in the game
#   confirm   asks a person before: danger, all, after-foreign-text, never
#   ask-in-program  true also asks whoever sits at the program of the agent
#   list      how the agent sees its functions: auto, short, all
#   ends      the day or time it ends: 2027-01-31
#   addresses the only addresses it may come from: [\"10.0.0.5\", \"192.168.0.0/16\"]
#   paused    true lets it rest
#   limits    calls-a-minute, calls-at-once, jobs-at-once, pictures-a-minute, questions,
#             questions-a-minute, log-mb-a-day, files-mb-a-day, blocks-a-call, blocks-an-hour
#   lifted    the locks the owner has lifted: questions, secrets, private, limits, own-folder,
#             outside, loaded-worlds, server-settings
#   held      what the console has set, which only it loosens: pause, confirm, limits, rights,
#             area
";

/// The words for [`Listing`].
pub const LISTINGS: &[(&str, Listing)] = &[
    ("auto", Listing::Auto),
    ("short", Listing::Short),
    ("all", Listing::All),
];

const HOLDS: &[(&str, Held)] = &[
    ("pause", Held::Pause),
    ("confirm", Held::Confirm),
    ("limits", Held::Limits),
    ("rights", Held::Rights),
    ("area", Held::Area),
];

/// The word of a value.
pub fn word<T: PartialEq + Copy>(words: &[(&'static str, T)], value: T) -> &'static str {
    let found = words.iter().find(|(_, known)| *known == value);
    found.map_or("", |(word, _)| word)
}

fn by_word<T: Copy>(words: &[(&'static str, T)], typed: &str) -> Option<T> {
    let found = words.iter().find(|(word, _)| *word == typed);
    found.map(|(_, value)| *value)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    keys: BTreeMap<String, toml::Value>,
}

/// A key as the file has it. A field nobody knows is a mistake: it could have been meant to deny
/// something.
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Written {
    name: String,
    level: String,
    #[serde(default)]
    rights: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    worlds: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<WrittenArea>,
    #[serde(skip_serializing_if = "Option::is_none")]
    only: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ask_in_program: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    list: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ends: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addresses: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    paused: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    made_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    held: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lifted: Vec<String>,
    secret_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_before_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_before_until: Option<String>,
    #[serde(default, skip_serializing_if = "WrittenLimits::is_empty")]
    limits: WrittenLimits,
}

#[derive(Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct WrittenLimits {
    #[serde(skip_serializing_if = "Option::is_none")]
    calls_a_minute: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    calls_at_once: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    jobs_at_once: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pictures_a_minute: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    questions: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    questions_a_minute: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log_mb_a_day: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files_mb_a_day: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocks_a_call: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocks_an_hour: Option<u32>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WrittenArea {
    world: String,
    from: [i32; 3],
    to: [i32; 3],
}

impl WrittenLimits {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

fn lock(typed: &str) -> Result<Lock, Message> {
    let found = LOCKS.iter().find(|about| about.name == typed);
    found
        .map(|about| about.lock)
        .ok_or_else(|| not("lifted", typed))
}

/// What is wrong with a value of a key.
fn not(field: &str, value: &str) -> Message {
    Message::new("keyfile.wrong-value").arg(field).arg(value)
}

impl Written {
    fn of(key: &Key) -> Self {
        let before = key.before.as_ref();
        let limits = key.limits;
        Self {
            name: key.name.clone(),
            level: key.level.clone(),
            rights: key.rights.iter().map(ToString::to_string).collect(),
            worlds: key.worlds.clone(),
            area: key.area.clone().map(|area| WrittenArea {
                world: area.world,
                from: area.from,
                to: area.to,
            }),
            only: key.ceiling.clone(),
            confirm: Some(word(CONFIRMS, key.confirm).to_owned()),
            ask_in_program: key.asks_program,
            list: (key.listing != Listing::Auto).then(|| word(LISTINGS, key.listing).to_owned()),
            ends: key.ends.map(time::text),
            addresses: key.addresses.iter().map(Net::to_string).collect(),
            paused: key.is_paused,
            made: Some(time::text(key.made)),
            made_by: key.by.clone(),
            held: key
                .held
                .iter()
                .map(|held| word(HOLDS, *held).to_owned())
                .collect(),
            lifted: LOCKS
                .iter()
                .filter(|about| key.lifted.contains(&about.lock))
                .map(|about| about.name.to_owned())
                .collect(),
            secret_sha256: hex(&key.hash),
            secret_before_sha256: before.map(|(hash, _)| hex(hash)),
            secret_before_until: before.map(|(_, until)| time::text(*until)),
            limits: WrittenLimits {
                calls_a_minute: limits.calls_a_minute,
                calls_at_once: limits.calls_at_once,
                jobs_at_once: limits.jobs_at_once,
                pictures_a_minute: limits.pictures_a_minute,
                questions: limits.questions,
                questions_a_minute: limits.questions_a_minute,
                log_mb_a_day: limits.log_mb_a_day,
                files_mb_a_day: limits.files_mb_a_day,
                blocks_a_call: limits.blocks_a_call,
                blocks_an_hour: limits.blocks_an_hour,
            },
        }
    }

    fn read(self) -> Result<Key, Message> {
        let read_time = |field: &str, text: &String| time::parse(text).ok_or(not(field, text));
        let read_hash = |field: &str, text: &String| from_hex(text).ok_or(not(field, text));
        let rights = self.rights.iter().map(|right| Entry::parse(right));
        let confirm = self
            .confirm
            .as_deref()
            .map_or(Ok(Confirm::Danger), |typed| {
                by_word(CONFIRMS, typed).ok_or_else(|| not("confirm", typed))
            })?;
        let listing = self.list.as_deref().map_or(Ok(Listing::Auto), |typed| {
            by_word(LISTINGS, typed).ok_or_else(|| not("list", typed))
        })?;
        let before: Option<Hash> = self
            .secret_before_sha256
            .as_ref()
            .map(|text| read_hash("secret-before-sha256", text))
            .transpose()?;
        let until = self
            .secret_before_until
            .as_ref()
            .map(|text| read_time("secret-before-until", text))
            .transpose()?;
        let addresses = self.addresses.iter();
        let addresses =
            addresses.map(|text| Net::parse(text).ok_or_else(|| not("addresses", text)));
        let held = self.held.iter();
        let held = held.map(|typed| by_word(HOLDS, typed).ok_or_else(|| not("held", typed)));
        let ends = self.ends.as_ref().map(|text| read_time("ends", text));
        let made = self.made.as_ref().map(|text| read_time("made", text));
        if let Some(world) = self
            .worlds
            .iter()
            .flatten()
            .find(|world| Entry::parse(&format!("{}{world}", crate::node::WORLD)).is_err())
        {
            return Err(not("worlds", world));
        }
        let area = self.area.map(|own| {
            let area = Area::new(&own.world, own.from, own.to);
            area.ok_or_else(|| not("area", &own.world))
        });
        Ok(Key {
            hash: read_hash("secret-sha256", &self.secret_sha256)?,
            name: self.name,
            level: self.level,
            rights: rights.collect::<Result<_, _>>()?,
            worlds: self.worlds,
            area: area.transpose()?,
            ceiling: self.only,
            by: self.made_by,
            held: held.collect::<Result<_, _>>()?,
            lifted: self
                .lifted
                .iter()
                .map(|typed| lock(typed))
                .collect::<Result<_, _>>()?,
            before: before.zip(until),
            is_paused: self.paused,
            ends: ends.transpose()?,
            addresses: addresses.collect::<Result<_, _>>()?,
            confirm,
            asks_program: self.ask_in_program,
            listing,
            limits: OwnLimits {
                calls_a_minute: self.limits.calls_a_minute,
                calls_at_once: self.limits.calls_at_once,
                jobs_at_once: self.limits.jobs_at_once,
                pictures_a_minute: self.limits.pictures_a_minute,
                questions: self.limits.questions,
                questions_a_minute: self.limits.questions_a_minute,
                log_mb_a_day: self.limits.log_mb_a_day,
                files_mb_a_day: self.limits.files_mb_a_day,
                blocks_a_call: self.limits.blocks_a_call,
                blocks_an_hour: self.limits.blocks_an_hour,
            },
            made: made.transpose()?.unwrap_or(0),
        })
    }
}

/// The keys by id.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    all: BTreeMap<String, Arc<Key>>,
    /// Whether the file has something that could not be read. Writing it would lose that.
    is_damaged: bool,
}

impl Keys {
    /// Reads the file. A key with a mistake does not count, and the others do.
    pub fn read(folder: &Path) -> (Self, Vec<Problem>) {
        let damaged = |problem| {
            let keys = Self {
                is_damaged: true,
                ..Self::default()
            };
            (keys, vec![problem])
        };
        let text = match fs::read_to_string(folder.join(FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Default::default(),
            Err(error) => return damaged(Problem::failed(FILE, &error)),
        };
        match toml::from_str::<File>(&text) {
            Ok(file) => Self::of(file),
            Err(error) => {
                let line = error.span().map(|span| {
                    let before = text.get(..span.start).unwrap_or_default();
                    before.lines().count().max(1)
                });
                let mut problem = Problem::of(FILE, Message::text(error.message()));
                problem.line = line;
                damaged(problem)
            }
        }
    }

    fn of(file: File) -> (Self, Vec<Problem>) {
        let (mut keys, mut problems) = (Self::default(), Vec::new());
        for (id, written) in file.keys {
            let read = written.try_into::<Written>();
            let read = read.map_err(|error| Message::text(error.message()));
            let is_id = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
            let read = read.and_then(Written::read);
            let read = if is_id { read } else { Err(not("keys", &id)) };
            match read {
                Ok(key) => {
                    keys.all.insert(id, Arc::new(key));
                }
                Err(what) => {
                    let mut problem = Problem::of(FILE, what);
                    problem.key = format!("keys.{id}");
                    problems.push(problem);
                    keys.is_damaged = true;
                }
            }
        }
        (keys, problems)
    }

    /// Writes the file.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        let mut text = ABOUT.to_owned();
        // Writing into a text cannot fail.
        for (id, key) in &self.all {
            let mut table = toml::Table::try_from(Written::of(key)).map_err(io::Error::other)?;
            let own = ["area", "limits"].map(|name| (name, table.remove(name)));
            let _ = write!(text, "\n[keys.{id}]\n{table}");
            for (name, own) in own {
                if let Some(toml::Value::Table(own)) = own {
                    let _ = write!(text, "[keys.{id}.{name}]\n{own}");
                }
            }
        }
        write_private(&folder.join(FILE), text.as_bytes())
    }

    /// Whether the file has something that could not be read, so that nothing may be changed.
    pub fn check(&self) -> Result<(), Text> {
        if self.is_damaged {
            return Err(Text {
                key: "keyfile.damaged",
                args: Vec::new(),
            });
        }
        Ok(())
    }

    /// The key with an id.
    pub fn get(&self, id: &str) -> Option<&Arc<Key>> {
        self.all.get(id)
    }

    /// The id of the key with this name, in any case, or this id.
    pub fn find(&self, named: &str) -> Option<&str> {
        let is_named =
            |(id, key): &(&String, &Arc<Key>)| *id == named || key.name.eq_ignore_ascii_case(named);
        self.all.iter().find(is_named).map(|(id, _)| id.as_str())
    }

    /// All keys with their ids.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<Key>)> {
        self.all.iter().map(|(id, key)| (id.as_str(), key))
    }

    /// Adds or replaces a key.
    pub fn set(&mut self, id: &str, key: Key) {
        self.all.insert(id.to_owned(), Arc::new(key));
    }

    /// Takes a key away.
    pub fn remove(&mut self, id: &str) {
        self.all.remove(id);
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.all.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// Writes a file that only the user of the server can read, at once from the first byte. Whenever
/// the server stops meanwhile, either the old file is there or the whole new one.
pub fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    match fs::remove_file(&part) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;
    use crate::key::hash;

    #[test]
    fn keys_come_back_from_their_file() {
        let folder = folder("keys");
        let key = Key {
            name: "a \"helper\"".to_owned(),
            level: "look".to_owned(),
            rights: vec![Entry::parse("-players.*").unwrap()],
            worlds: Some(vec!["event_*".to_owned()]),
            area: Area::new("event_1", [0, 60, 0], [9, 70, -9]),
            ceiling: Some(vec!["soulmcp.fn.me".to_owned()]),
            by: Some("ann".to_owned()),
            held: [Held::Pause, Held::Rights].into(),
            lifted: [Lock::Secrets, Lock::Limits].into(),
            hash: hash("x"),
            before: Some((hash("y"), 1_800_000_000)),
            is_paused: true,
            ends: Some(1_900_000_000),
            addresses: vec![Net::parse("10.0.0.1").unwrap()],
            confirm: Confirm::Never,
            asks_program: true,
            listing: Listing::Short,
            limits: OwnLimits {
                calls_a_minute: Some(5),
                blocks_an_hour: Some(4_000_000_000),
                ..OwnLimits::default()
            },
            made: 1_700_000_000,
        };
        let mut keys = Keys::default();
        keys.set("k1", key.clone());
        keys.set(
            "k2",
            Key {
                limits: OwnLimits::default(),
                before: None,
                ..key.clone()
            },
        );
        keys.write(&folder).unwrap();
        let (read, problems) = Keys::read(&folder);
        assert_eq!((problems, read.len()), (vec![], 2));
        assert_eq!(**read.get("k1").unwrap(), key);
        assert_eq!(read.find("A \"HELPER\""), Some("k1"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(folder.join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_key_with_a_mistake_does_not_count_and_is_not_lost() {
        let folder = folder("keys-wrong");
        let secret = hex(&hash("x"));
        let good = format!("name = 'a'\nlevel = 'look'\nsecret-sha256 = '{secret}'\n");
        let read = |text: &str| {
            fs::write(folder.join(FILE), text).unwrap();
            Keys::read(&folder)
        };
        let wrong = [
            "right = ['-players.*']",
            "rights = ['a b']",
            "confirm = 'maybe'",
            "ends = 'x'",
            "lifted = ['all']",
        ];
        for wrong in wrong {
            let (keys, problems) = read(&format!("[keys.k1]\n{good}[keys.k2]\n{good}{wrong}\n"));
            assert_eq!((keys.len(), problems.len()), (1, 1), "{wrong}");
            assert_eq!(problems[0].key, "keys.k2");
            assert!(keys.check().is_err());
        }
        let (keys, problems) = read("\n\n[keys.k1\n");
        assert_eq!((keys.len(), problems[0].line), (0, Some(3)));
        assert!(read(&format!("[keys.k1]\n{good}")).0.check().is_ok());
    }
}
