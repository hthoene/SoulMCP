//! Data packs that agents write: what may be in one, and how a new version takes the place of the
//! old one so that no broken pack is left when the server dies.
//!
//! The functions of a pack run as the server, without anybody who could be asked. So each line of
//! one that an agent brings in has to be a command its key could run anyway, and one about which
//! nobody would be asked. What cannot be told from the text alone is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::commands::{Commands, May};
use crate::files::put::KEPT;
use crate::files::{Dir, Kind};
use crate::key::{hash, hex};
use crate::keys::write_private;
use crate::rights::Rights;
use crate::settings::Commands as Settings;

/// The description of a pack, in its folder.
pub const META: &str = "pack.mcmeta";
/// Files a pack may have to be changed here, and their bytes together.
const MOST_FILES: usize = 5_000;
const MOST_BYTES: u64 = 64_000_000;
/// Folders in each other.
const DEEPEST: usize = 24;
/// Bytes of a file that is looked into.
pub const MOST_TEXT: u64 = 1 << 20;

/// What the server reads anew at each reload, so that a mistake in it shows at once.
const JSON: [&str; 6] = [
    "advancement",
    "item_modifier",
    "loot_table",
    "predicate",
    "recipe",
    "slot_source",
];
/// The same for tags. Those of what is only read at a start are read anew as well.
const TAGS: [&str; 6] = [
    "block",
    "entity_type",
    "fluid",
    "function",
    "game_event",
    "item",
];
/// What the server only reads when it starts. A mistake in it can keep it from starting, and only a
/// check finds it before. Tests of the game are missing: nothing but `/test` uses them.
const START: [&str; 52] = [
    "banner_pattern",
    "block_sound_set",
    "block_transformer",
    "cat_sound_variant",
    "cat_variant",
    "chat_type",
    "chicken_sound_variant",
    "chicken_variant",
    "cow_sound_variant",
    "cow_variant",
    "damage_type",
    "decorated_pot_pattern",
    "dialog",
    "dimension",
    "dimension_type",
    "dispense_behavior",
    "enchantment",
    "enchantment_provider",
    "frog_variant",
    "instrument",
    "jukebox_song",
    "painting_variant",
    "pig_sound_variant",
    "pig_variant",
    "sulfur_cube_archetype",
    "timeline",
    "trade_set",
    "trial_spawner",
    "trim_material",
    "trim_pattern",
    "villager_trade",
    "wolf_sound_variant",
    "wolf_variant",
    "world_clock",
    "worldgen/biome",
    "worldgen/block_state_provider",
    "worldgen/carver",
    "worldgen/density_function",
    "worldgen/feature",
    "worldgen/flat_level_generator_preset",
    "worldgen/material_condition",
    "worldgen/material_rule",
    "worldgen/multi_noise_biome_source_parameter_list",
    "worldgen/noise",
    "worldgen/noise_settings",
    "worldgen/placed_feature",
    "worldgen/processor_list",
    "worldgen/structure",
    "worldgen/structure_set",
    "worldgen/template_pool",
    "worldgen/world_preset",
    "zombie_nautilus_variant",
];

/// Commands that run others and whose words tell which.
const RUNNERS: [&str; 4] = ["execute", "function", "return", "schedule"];
/// Commands for lines that are only whole when they run. None of them has a word that could become a
/// command.
const FILLED: [&str; 17] = [
    "effect",
    "experience",
    "me",
    "msg",
    "particle",
    "playsound",
    "say",
    "scoreboard",
    "stopsound",
    "teammsg",
    "teleport",
    "tell",
    "time",
    "tp",
    "w",
    "weather",
    "xp",
];

/// What `$scoreboard players` may do. The other lines of the command have texts in them, which could
/// be put together from words that are harmless alone.
const SCORES: [&str; 8] = [
    "add",
    "enable",
    "get",
    "operation",
    "remove",
    "reset",
    "set",
    "test",
];

/// What a file of a pack is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// The description of the pack.
    Meta,
    /// A function, by its id.
    Function(String),
    /// Something else, by its id.
    Json(String),
    /// Something that counts only from the next start of the server on, by its id.
    Start(String),
    /// A tag, by its id. `runs` are the functions of a tag that the server runs by itself.
    Tag {
        /// Its id.
        id: String,
        /// When it runs them, in words.
        runs: Option<&'static str>,
    },
}

impl Part {
    /// What a file is by its path in the pack, or why it may not be there.
    pub fn of(path: &str) -> Result<Self, String> {
        if path == META {
            return Ok(Self::Meta);
        }
        let shown = || format!("\"{}\"", path.escape_debug());
        let is_letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c);
        let names: Vec<&str> = path.split('/').collect();
        let is_name = |name: &&str| {
            !name.is_empty() && name.chars().all(is_letter) && !name.chars().all(|c| c == '.')
        };
        if path.len() > 200 || !names.iter().all(is_name) {
            return Err(format!(
                "{} is no path in a data pack: small letters, digits, _, -, . and / between folders, such \
                 as data/shop/function/open.mcfunction.",
                shown()
            ));
        }
        let unknown = || {
            format!(
                "{} cannot be there. Agents write {META}, data/<name>/function/*.mcfunction, \
                 data/<name>/<kind>/*.json for {} and what counts from the next start of the server on: {}. \
                 And tags, data/<name>/tags/<kind>/*.json, for the latter and for {}. A person puts all else \
                 there, such as structures.",
                shown(),
                JSON.join(", "),
                START.join(", "),
                TAGS.join(", ")
            )
        };
        let ["data", space, rest @ ..] = names.as_slice() else {
            return Err(unknown());
        };
        let id = |name: &[&str], end: &str| {
            let name = name.join("/");
            let name = name
                .strip_suffix(end)
                .filter(|name| !name.is_empty() && !name.ends_with('/'));
            name.map(|name| format!("{space}:{name}"))
                .ok_or_else(unknown)
        };
        if let ["function", name @ ..] = rest {
            return Ok(Self::Function(id(name, ".mcfunction")?));
        }
        if let ["tags", rest @ ..] = rest {
            let tag = below(&TAGS, rest).or_else(|| below(&START, rest));
            let (kind, name) = tag.ok_or_else(unknown)?;
            let id = id(name, ".json")?;
            let runs = match (kind, id.as_str()) {
                ("function", "minecraft:tick") => Some("in each tick"),
                ("function", "minecraft:load") => Some("at each start and reload"),
                _ => None,
            };
            return Ok(Self::Tag { id, runs });
        }
        if let Some((_, name)) = below(&JSON, rest) {
            return Ok(Self::Json(id(name, ".json")?));
        }
        let (_, name) = below(&START, rest).ok_or_else(unknown)?;
        Ok(Self::Start(id(name, ".json")?))
    }

    /// Whether the file with this path counts only from the next start of the server on.
    pub fn is_for_start(path: &str) -> bool {
        matches!(Self::of(path), Ok(Self::Start(_)))
    }
}

/// Which of these kinds a path begins with, and what stands behind it.
fn below<'a, 'n>(
    kinds: &[&'static str],
    path: &'a [&'n str],
) -> Option<(&'static str, &'a [&'n str])> {
    kinds.iter().find_map(|kind| {
        let (folders, name) = path.split_at_checked(kind.split('/').count())?;
        (folders.join("/") == *kind && !name.is_empty()).then_some((*kind, name))
    })
}

impl Part {
    /// What a person has to know of a new text of this file, beside its path: it runs a function by
    /// itself, or takes the place of what others have.
    pub fn effect(&self, text: &str) -> Option<&'static str> {
        let value: Value = serde_json::from_str(text).ok()?;
        match self {
            Self::Json(_) => value
                .get("rewards")?
                .get("function")
                .map(|_| "runs a function by itself for each player who has done what it asks for"),
            Self::Start(_) if has_text(&value, "minecraft:run_function", "run_function") => {
                Some("runs a function by itself while it works, from the next start on")
            }
            Self::Start(id) => id
                .starts_with("minecraft:")
                .then_some("takes the place of what the game itself has"),
            Self::Tag { .. } => (value.get("replace")? == true)
                .then_some("replaces what all packs before it have in this tag"),
            Self::Meta | Self::Function(_) => None,
        }
    }
}

/// Whether one of two texts is anywhere in it.
fn has_text(value: &Value, one: &str, other: &str) -> bool {
    match value {
        Value::String(text) => text == one || text == other,
        Value::Array(all) => all.iter().any(|value| has_text(value, one, other)),
        Value::Object(all) => all.values().any(|value| has_text(value, one, other)),
        _ => false,
    }
}

/// What a line of a function may run.
#[derive(Clone, Copy, Debug)]
pub struct Bounds<'a> {
    /// The commands of the server.
    pub commands: &'a Commands,
    /// The rights of the key.
    pub rights: &'a Rights,
    /// The settings for commands.
    pub settings: &'a Settings,
    /// Commands about which a person is always asked.
    pub asks: &'a [String],
    /// The functions of the pack.
    pub own: &'a BTreeSet<String>,
}

fn shown(word: &str) -> String {
    crate::hide::line(word, 64)
}

impl Bounds<'_> {
    /// Looks at the text of a file. `before` is the description of the pack as it was.
    pub fn check(&self, part: &Part, text: &str, before: Option<&str>) -> Result<(), String> {
        // Whatever reads the lines, they are the same for all.
        let is_hidden = |c: char| c != '\n' && c != '\t' && crate::hide::is_invisible(c);
        if text.replace("\r\n", "\n").chars().any(is_hidden) {
            return Err("it has a character in it that nobody sees.".to_owned());
        }
        match part {
            Part::Meta => meta(text, before),
            Part::Function(_) => {
                for (number, line) in (1..).zip(text.lines()) {
                    self.line(line)
                        .map_err(|why| format!("line {number}: {why}"))?;
                }
                Ok(())
            }
            Part::Json(_) | Part::Start(_) | Part::Tag { .. } => json(text).map(drop),
        }
    }

    /// Looks at a line of a function.
    fn line(&self, line: &str) -> Result<(), String> {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            return Ok(());
        }
        let (is_filled, line) = match line.strip_prefix('$') {
            Some(line) => (true, line),
            None => (false, line),
        };
        let words = words(line);
        let name = self.command(line, is_filled)?;
        if !["execute", "return"].contains(&name.as_str()) {
            return Ok(());
        }
        // Behind each of these words stands a command. In a name it may only look so, and then the
        // line is refused as well: better one too many.
        let runs = words.iter().zip(words.iter().skip(1));
        for (_, (at, _)) in runs.filter(|((_, word), _)| *word == "run") {
            self.command(line.get(*at..).unwrap_or_default(), false)?;
        }
        Ok(())
    }

    /// Looks at one command with all behind it, and answers its name.
    fn command(&self, line: &str, is_filled: bool) -> Result<String, String> {
        let words: Vec<_> = line.split_whitespace().collect();
        let first = shown(words.first().copied().unwrap_or_default());
        let command = self.commands.of_line(line).ok_or_else(|| {
            format!("the server has no command {first}. In a function it stands without a slash.")
        })?;
        let name = Commands::own_name(command);
        let is_of_server = command
            .node
            .as_ref()
            .is_some_and(|node| node.starts_with("soulshale."));
        if command.owner.is_some() || is_of_server || name == "soulshale" {
            return Err(format!(
                "{first} is no command of the game, and in a function it would run as the server."
            ));
        }
        let is_closed = !matches!(
            self.commands.may(self.rights, command, line, self.settings),
            May::ByName | May::Free
        );
        if is_closed {
            return Err(format!("your key may not run {first}."));
        }
        if ["datapack", "reload"].contains(&name.as_str())
            || self.commands.always_asks(command, line, self.asks)
        {
            return Err(format!(
                "about {first} a person is asked each time, and nobody can be when a function runs."
            ));
        }
        // Rules of the game have such names.
        if name != "gamerule" && self.commands.puts_one(command, line) {
            return Err(format!(
                "with \"command\" or \\ in it {first} could hide another command."
            ));
        }
        if is_filled && !FILLED.contains(&name.as_str()) {
            return Err(format!(
                "a line with $ is only whole when it runs, and that is possible with {} alone.",
                FILLED.join(", ")
            ));
        }
        // What is filled in could be just the line about which somebody is asked.
        let first_of = |ask: &String| ask.split_whitespace().next().map(str::to_owned);
        let firsts: Vec<_> = self.asks.iter().filter_map(first_of).collect();
        if is_filled && self.commands.always_asks(command, line, &firsts) {
            return Err(format!(
                "about some lines of {first} a person is asked each time, and one with $ could become one."
            ));
        }
        if is_filled
            && name == "scoreboard"
            && !matches!(words.get(1..3), Some(["players", what]) if SCORES.contains(what))
        {
            return Err(format!(
                "a line with $ changes only scores: scoreboard players {}.",
                SCORES.join(", ")
            ));
        }
        if self.commands.is_nested(command, self.settings) && !RUNNERS.contains(&name.as_str()) {
            return Err(format!("{first} runs other commands."));
        }
        // Words for the lines with $ of another pack would become commands there.
        let called = match (name.as_str(), words.get(1)) {
            ("function", Some(called)) => Some((*called, words.len() > 2)),
            _ => None,
        };
        if let Some((called, true)) = called {
            let called = if called.contains(':') {
                called.to_owned()
            } else {
                format!("minecraft:{called}")
            };
            if !self.own.contains(&called) {
                return Err(format!(
                    "{} is no function of this pack, so nothing can be handed to it.",
                    shown(&called)
                ));
            }
        }
        Ok(name)
    }
}

/// The words of a line, each with where it begins.
fn words(line: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    for (at, c) in line.char_indices().chain([(line.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(at),
            (true, Some(from)) => {
                words.push((from, line.get(from..at).unwrap_or_default()));
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// Reads JSON in which no command can hide: texts in it can have one behind a click, and items one in
/// a block.
fn json(text: &str) -> Result<Value, String> {
    let value = serde_json::from_str(text).map_err(|error| format!("it is no JSON: {error}."))?;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter == '\\' && !matches!(letters.next(), Some('"' | '/' | 'n')) {
            return Err(
                "besides \\\" and \\n no \\ may be in it: it could hide a command.".to_owned(),
            );
        }
    }
    if text.to_lowercase().contains("command") {
        return Err(
            "it has \"command\" in it. A command in a text or a block would run later, and nobody \
             looks at it. Functions have commands."
                .to_owned(),
        );
    }
    Ok(value)
}

/// The description: only its own part can change. What hides or replaces files counts for things
/// nobody can check before the next start.
fn meta(text: &str, before: Option<&str>) -> Result<(), String> {
    let others = |text: &str| -> Option<(Map<String, Value>, Option<Value>)> {
        let Ok(Value::Object(mut fields)) = serde_json::from_str(text) else {
            return None;
        };
        let pack = fields.remove("pack");
        Some((fields, pack))
    };
    json(text)?;
    let (new, pack) = others(text).ok_or("it has to be an object with pack in it.")?;
    let has_text = pack.is_some_and(|pack| pack.get("description").is_some());
    if !has_text {
        return Err(
            "it needs {\"pack\": {\"description\": \"…\", …}} with the format of the game's version."
                .to_owned(),
        );
    }
    let old = before
        .and_then(others)
        .map(|(old, _)| old)
        .unwrap_or_default();
    if new != old {
        return Err(
            "besides pack nothing in it can be changed here, such as filter and overlays."
                .to_owned(),
        );
    }
    Ok(())
}

/// Whether a description has more than what every pack has.
pub fn has_more(text: &str) -> bool {
    meta(text, None).is_err()
}

/// What is in a pack: the files by their paths, with their bytes and when they were changed.
pub type Files = BTreeMap<String, (u64, u128)>;

/// What a yes for a pack counts for: each of its files as it is.
pub fn state(files: &Files) -> String {
    let lines = files.iter();
    let lines = lines.map(|(path, (bytes, changed))| format!("{path}\n{bytes} {changed}\n"));
    hex(&hash(&lines.collect::<String>()))
}

/// Whether a new pack may be called like this: its name stands among our own words in a question.
pub fn is_plain_name(name: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
    name.len() <= 64 && name.chars().all(is_plain)
}

fn odd(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Goes through all files of a pack. One with links in it or very many files is refused.
fn walk(
    folder: &Dir,
    above: &str,
    files: &mut Files,
    bytes: &mut u64,
    each: &mut dyn FnMut(&Dir, &str, &str) -> io::Result<()>,
) -> io::Result<()> {
    if above.matches('/').count() > DEEPEST {
        return Err(odd("its folders lie too deep in each other".to_owned()));
    }
    for name in folder.names(MOST_FILES + 1)? {
        let about = folder.about(&name)?;
        let path = format!("{above}{name}");
        match about.kind {
            Kind::Folder => {
                each(folder, &name, &format!("{path}/"))?;
                walk(
                    &folder.folder(&name)?,
                    &format!("{path}/"),
                    files,
                    bytes,
                    each,
                )?;
            }
            Kind::File => {
                *bytes += about.size;
                files.insert(path.clone(), (about.size, about.modified));
                if files.len() > MOST_FILES || *bytes > MOST_BYTES {
                    return Err(odd(format!(
                        "it has more than {MOST_FILES} files or {} MB, which is too much to be changed here",
                        MOST_BYTES / 1_000_000
                    )));
                }
                each(folder, &name, &path)?;
            }
            _ => return Err(odd(format!("{path} in it is a link or no file"))),
        }
    }
    Ok(())
}

/// The files of a pack, and their bytes together.
pub fn files(pack: &Dir) -> io::Result<(Files, u64)> {
    let (mut files, mut bytes) = (Files::new(), 0);
    walk(pack, "", &mut files, &mut bytes, &mut |_, _, _| Ok(()))?;
    Ok((files, bytes))
}

fn open(pack: &Dir, path: &str) -> io::Result<fs::File> {
    let (mut folder, mut rest) = (None, path);
    while let Some((name, next)) = rest.split_once('/') {
        folder = Some(folder.as_ref().unwrap_or(pack).folder(name)?);
        rest = next;
    }
    Ok(folder.as_ref().unwrap_or(pack).file(rest)?.0)
}

/// Whether a pack has a file.
pub fn has(pack: &Dir, path: &str) -> bool {
    open(pack, path).is_ok()
}

/// Reads a text of a pack by its path.
pub fn text(pack: &Dir, path: &str) -> io::Result<String> {
    let file = open(pack, path)?;
    let mut text = String::new();
    file.take(MOST_TEXT + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MOST_TEXT {
        return Err(odd(format!("{path} is too large to be looked into")));
    }
    Ok(text)
}

/// Makes a copy of a pack in a folder of ours that is not there yet, with other texts for some files
/// and without those that have none. All of it is on the disk afterwards.
pub fn build(
    old: Option<&Dir>,
    to: &Path,
    changes: &BTreeMap<String, Option<String>>,
) -> io::Result<()> {
    fs::create_dir(to)?;
    if let Some(old) = old {
        let (mut files, mut bytes) = (Files::new(), 0);
        walk(
            old,
            "",
            &mut files,
            &mut bytes,
            &mut |folder, name, path| {
                if path.ends_with('/') {
                    return fs::create_dir(to.join(path));
                }
                if changes.contains_key(path) {
                    return Ok(());
                }
                let (mut from, _) = folder.file(name)?;
                let mut copy = fs::File::create_new(to.join(path))?;
                io::copy(&mut from, &mut copy)?;
                copy.sync_all()
            },
        )?;
    }
    for (path, text) in changes {
        let Some(text) = text else {
            continue;
        };
        let path = to.join(path);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&path, text)?;
        fs::File::open(&path)?.sync_all()?;
    }
    sync_folders(to)
}

fn sync_folders(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_folders(&entry.path())?;
        }
    }
    crate::undo::sync(folder)
}

/// A change of a pack about which the server has not said yet that it can read it. It stands in a
/// file until then, so the next start knows what to put back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    /// The folder of the pack.
    pub pack: PathBuf,
    /// The folder with the old one, below [`KEPT`].
    pub kept: Option<PathBuf>,
    /// What is at the place now goes if there is no old one.
    pub is_new: bool,
    /// How it is taken back, which does not count any more once the old one is back.
    pub undo: Option<PathBuf>,
}

/// The file of the trial, in our folder.
const TRIAL: &str = "datapack-trial.json";
/// Where packs go that were only switched on, in our folder.
const ASIDE: &str = "datapacks-set-aside";

impl Trial {
    /// Lets the new version take the place of the old one. `coming` is a folder of ours on the same
    /// disk. If something fails, all is as before.
    pub fn begin(&self, own: &Path, coming: Option<&Path>) -> io::Result<()> {
        if self.is_new && self.pack.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.note(own)?;
        let change = || -> io::Result<()> {
            if let Some(kept) = &self.kept {
                rename(&self.pack, &kept.join(KEPT))?;
            }
            if let Some(coming) = coming {
                rename(coming, &self.pack)?;
            }
            Ok(())
        };
        change().or_else(|error| self.put_back(own).and(Err(error)))
    }

    /// Only writes it down.
    pub fn note(&self, own: &Path) -> io::Result<()> {
        write_private(&own.join(TRIAL), &serde_json::to_vec(self)?)?;
        crate::undo::sync(own)
    }

    /// The server has read it: it stays.
    pub fn succeeds(&self, own: &Path) -> io::Result<()> {
        gone(fs::remove_file(own.join(TRIAL)))?;
        crate::undo::sync(own)
    }

    /// Puts back what was there. It can be done again if it was cut off.
    pub fn put_back(&self, own: &Path) -> io::Result<()> {
        let kept = self.kept.as_ref().map(|kept| kept.join(KEPT));
        let kept = kept.filter(|kept| kept.exists());
        if (kept.is_some() || self.is_new) && self.pack.symlink_metadata().is_ok() {
            // In one step, so that the server never sees a half of it.
            let bad = own.join("datapack-bad");
            gone(fs::remove_dir_all(&bad))?;
            fs::rename(&self.pack, &bad)?;
            fs::remove_dir_all(&bad)?;
        }
        if let Some(kept) = kept {
            rename(&kept, &self.pack)?;
        }
        self.succeeds(own)
    }

    /// Before the server reads its packs: puts back what an end of the server has left untried, and
    /// says what it has done.
    pub fn recover(own: &Path) -> io::Result<Option<String>> {
        let text = match fs::read(own.join(TRIAL)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            text => text?,
        };
        let trial: Self = serde_json::from_slice(&text)?;
        let name = trial.pack.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let begun = "the server has stopped before it had read the data pack";
        if trial.kept.is_none() && !trial.is_new {
            // It was only switched on, and stays on in the files of the world.
            if !trial.pack.exists() {
                trial.succeeds(own)?;
                return Ok(None);
            }
            let aside = own.join(ASIDE);
            crate::undo::make_private(&aside)?;
            let free = (1..).map(|number| aside.join(format!("{name}-{number}")));
            let to = free.into_iter().find(|to: &PathBuf| !to.exists());
            let to = to.unwrap_or_else(|| aside.join(&name));
            rename(&trial.pack, &to)?;
            trial.succeeds(own)?;
            return Ok(Some(format!(
                "{begun} {name}, which was just being switched on. So that it cannot keep the server from \
                 starting it lies in {} now",
                to.display()
            )));
        }
        trial.put_back(own)?;
        if let Some(undo) = &trial.undo {
            gone(fs::remove_file(undo))?;
        }
        Ok(Some(format!(
            "{begun} {name} an agent had just changed: it is as before"
        )))
    }
}

/// Moves a folder, on the same disk only and never over another one that has something in it.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)?;
    for folder in [from.parent(), to.parent()].into_iter().flatten() {
        crate::undo::sync(folder)?;
    }
    Ok(())
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
