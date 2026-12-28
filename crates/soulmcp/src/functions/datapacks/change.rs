//! Gives a data pack another version and keeps the old one. The server checks it before, and what it
//! cannot read in spite of that goes again.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use soulkit_server::sdk::{PackChange, PackProblem, data_dir, raw, warn};
use soulmcp_core::commands::Commands;
use soulmcp_core::files::place::is_name;
use soulmcp_core::files::put::KEPT;
use soulmcp_core::files::{Dir, Kind};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::packs::{self, Files, META, Part, Trial};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, New};

use super::super::command::{allowed, known};
use super::super::tick::failed;
use super::super::worlds::extra::server;
use super::reload::{End, How as By, alone, check, each, on, run, told};

/// What begins the name of a pack that lies in the folder.
const FILE: &str = "file/";

/// Commands without which a key changes no pack: its functions run through the first, and the others
/// make it count.
const NEEDS: [&str; 3] = ["function", "datapack", "reload"];

/// A pack in the folder, as it is now.
#[derive(Debug)]
pub struct Pack {
    /// Its name without `file/`.
    pub name: String,
    /// Where it is or will be.
    pub path: PathBuf,
    /// Its folder, if it is there.
    pub folder: Option<Dir>,
    /// What is in it.
    pub files: Files,
    /// The bytes of it all.
    pub bytes: u64,
    /// Whether it is on.
    pub is_on: bool,
}

/// Refuses keys that could not do by commands what a pack does, and answers the commands there are.
pub fn may_change(call: &Call<'_>) -> Result<Commands, Stop> {
    let commands = known()?;
    if call.is_by_person() {
        return Ok(commands);
    }
    if !call.settings().commands.free {
        return Err(Stop::refused(
            "This needs free commands (commands.free in the settings), and only a person can change that.",
        ));
    }
    for command in NEEDS {
        allowed(call, &commands, command)?;
    }
    if !call.view.rights.may_touch_all() || call.view.key.area.is_some() {
        return Err(Stop::refused(
            "A data pack counts in all worlds, and your key may not touch all of them.",
        ));
    }
    Ok(commands)
}

/// The name of a pack in the folder, as an agent may write it.
pub fn name_of(pack: &str) -> Result<&str, Stop> {
    let name = pack.strip_prefix(FILE).unwrap_or(pack);
    if !is_name(name) || name.starts_with('.') {
        return Err(Stop::refused(
            "pack is the name of a pack in the folder of data packs, such as shop. datapacks.list has them.",
        ));
    }
    Ok(name)
}

/// The name of a pack among our own words.
pub fn shown(name: &str) -> String {
    if packs::is_plain_name(name) {
        name.to_owned()
    } else {
        format!("\"{name}\"")
    }
}

/// Which of these files other packs of the folder have, too, that are on, in words for a person. Of
/// each the last pack counts, but for tags. Nothing is known of zip files.
pub fn also_in_others(own: &str, paths: &[&String]) -> Result<Vec<String>, Stop> {
    let all = folder()?;
    let mut says = Vec::new();
    for pack in on()? {
        let Some(name) = pack.strip_prefix(FILE).filter(|name| *name != own) else {
            continue;
        };
        let Ok(folder) = Dir::open(&all.join(name)) else {
            continue;
        };
        let same = |path: &&String| {
            let is_one = path.starts_with("data/") && !path.contains("/tags/");
            is_one && packs::has(&folder, path)
        };
        let mut same = paths.iter().copied().filter(same);
        let Some(first) = same.next() else {
            continue;
        };
        let more = match same.count() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        says.push(format!(
            "The data pack {} has {}{more}, too: only the one of the last pack in the order counts.",
            shown(&hide::line(name, 100)),
            hide::line(first, 200)
        ));
    }
    Ok(says)
}

/// What single files do beside being there, for a question. Many of them do not hide the first.
pub fn effects(all: &[String]) -> String {
    const MOST: usize = 12;
    let mut text = String::new();
    for one in all.iter().take(MOST) {
        let _ = write!(text, " {one}");
    }
    if all.len() > MOST {
        let more = all.len() - MOST;
        let _ = write!(
            text,
            " {more} more files run by themselves or take the place of others."
        );
    }
    text
}

/// The full name of a pack in the folder.
pub fn id(name: &str) -> String {
    format!("{FILE}{name}")
}

fn broken(name: &str, error: &std::io::Error) -> Stop {
    Stop::Refused(format!(
        "Nothing has happened: the data pack {name}: {error}."
    ))
}

/// The folder of the packs. It is made with the first one.
fn folder() -> Result<PathBuf, Stop> {
    let folder = raw::data::data_pack_dir().map_err(failed)?;
    Ok(server()?.join(folder))
}

impl Pack {
    /// Looks at one.
    pub fn look(name: &str) -> Result<Self, Stop> {
        let all = folder()?;
        let path = all.join(name);
        let mut pack = Self {
            is_on: on()?.contains(&id(name)),
            name: name.to_owned(),
            path,
            folder: None,
            files: Files::new(),
            bytes: 0,
        };
        let failed = |error| broken(name, &error);
        let Ok(all) = Dir::open(&all) else {
            return Ok(pack);
        };
        match all.about(name) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(pack),
            Err(error) => return Err(failed(error)),
            Ok(about) if about.kind == Kind::Folder => {}
            Ok(_) => {
                return Err(Stop::Refused(format!(
                    "{name} is no folder but a file or a link, and nothing in it can be looked at or changed \
                     here."
                )));
            }
        }
        let folder = all.folder(name).map_err(failed)?;
        (pack.files, pack.bytes) = packs::files(&folder).map_err(failed)?;
        pack.folder = Some(folder);
        Ok(pack)
    }

    /// Whether there is one.
    pub const fn is_there(&self) -> bool {
        self.folder.is_some()
    }

    /// Its description, if it has one.
    pub fn meta(&self) -> Option<String> {
        let folder = self.folder.as_ref()?;
        packs::text(folder, META).ok()
    }

    /// What a yes counts for: the pack as it is now.
    pub fn fact(&self) -> String {
        format!("{} {} {}", self.name, self.is_on, packs::state(&self.files))
    }

    /// Its name among our own words. A person may have called it like a sentence.
    pub fn shown(&self) -> String {
        shown(&self.name)
    }

    /// What a new version of it does beside the files, in words for a person.
    pub fn effect(&self) -> &'static str {
        if self.is_on || !self.is_there() {
            RELOADS
        } else {
            "The pack is off, so nothing of it counts yet."
        }
    }
}

/// What comes of a reload.
pub const RELOADS: &str = "All data packs of the server are loaded anew for it: functions, recipes, loot \
    tables, advancements and tags of all of them count then as they lie on the disk, the functions of \
    #minecraft:load run again, and plugins that go by such data hear of it.";

/// What comes of files that are only read at a start.
pub const AT_START: &str = "What is in dimension, worldgen, enchantment and the like counts only from the \
    next start of the server on. New land is made by it then, and what is there stays as it is. A \
    dimension that is gone by then is not loaded any more, its files stay, and nobody checks what is \
    saved with a biome that goes.";

/// Whether some of these files are only read at a start.
pub fn for_start<'a>(mut paths: impl Iterator<Item = &'a String>) -> bool {
    paths.any(|path| Part::is_for_start(path))
}

/// Adds what every question about packs has.
pub fn asked(text: String, pack: &Pack) -> Question {
    Question::from(text).with_facts([pack.fact()])
}

/// The version that comes, in a folder of ours that is called like the pack: so the server checks it
/// in the place of the one that is there. It is gone with this, unless it has come.
pub struct Coming {
    /// The folder around it.
    around: PathBuf,
    path: PathBuf,
}

impl Coming {
    /// Has the next version of a pack made at a path where nothing is yet.
    pub fn new(pack: &Pack, make: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<Self, Stop> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let name = &pack.name;
        let failed_with = |error: std::io::Error| broken(name, &error);
        let own = data_dir().map_err(failed)?;
        let own = own.canonicalize().map_err(failed_with)?;
        let folder = own.join("datapack-coming");
        soulmcp_core::undo::make_private(&folder).map_err(failed_with)?;
        let around = folder.join(NEXT.fetch_add(1, Relaxed).to_string());
        // What an earlier run has left.
        let _ = fs::remove_dir_all(&around);
        let path = around.join(name);
        let coming = Self { around, path };
        fs::create_dir(&coming.around)
            .and_then(|()| make(&coming.path))
            .map_err(failed_with)?;
        Ok(coming)
    }

    /// Whether some of it is only read at a start.
    fn is_for_start(&self) -> Result<bool, Stop> {
        let files = Dir::open(&self.path).and_then(|folder| packs::files(&folder));
        let (files, _) = files.map_err(|error| broken("that comes", &error))?;
        Ok(for_start(files.keys()))
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.around);
    }
}

/// A change of a pack.
pub struct Change<'a> {
    /// What will have happened, as a sentence.
    pub about: String,
    /// The pack as it was looked at.
    pub pack: &'a Pack,
    /// What comes, if it does not only go.
    pub comes: Option<Coming>,
    /// Whether the server shall have it afterwards.
    pub counts: bool,
    /// What is new in it.
    pub own: Written,
    /// Older things that may go for good for it.
    pub named: Vec<u64>,
}

/// What is new in a version of a pack: all of it has to count.
#[derive(Debug, Default)]
pub struct Written {
    /// The paths of the files.
    pub files: Vec<String>,
    /// The tags among them, `#shop:all`: they are put together from the files of all packs.
    pub tags: Vec<String>,
}

impl Written {
    /// Whether a problem is about one of these files of the pack with this full name.
    fn has(&self, pack: &str, problem: &PackProblem) -> bool {
        problem.pack == pack && self.files.contains(&problem.file)
            || self.tags.contains(&problem.id)
    }
}

/// Has the server check the version of a pack that comes, or that the pack goes. One that is off is
/// checked only if it has what could keep the server from starting; for the rest the check comes when
/// it is switched on.
pub fn try_out(
    call: &Call<'_>,
    pack: &Pack,
    comes: Option<&Coming>,
    counts: bool,
    own: &Written,
) -> Result<(), Stop> {
    let id = id(&pack.name);
    let change = match comes {
        Some(coming) => {
            if !counts && !coming.is_for_start()? {
                return Ok(());
            }
            PackChange::EnableFile(&coming.path)
        }
        None if pack.is_on => PackChange::Disable(&id),
        None => return Ok(()),
    };
    check(call, change, |problem| own.has(&id, problem))
}

/// What has come of a change.
#[derive(Debug)]
pub struct Changed {
    /// The number with which it is taken back.
    pub undo: u64,
    /// What the server has left out of all packs, in words.
    pub left_out: Vec<String>,
}

/// Lines about what was left out.
const MOST_LEFT_OUT: usize = 20;

/// What the server has left out, in words.
pub fn left_out(call: &Call<'_>, problems: &[PackProblem]) -> Vec<String> {
    each(call, problems.iter().take(MOST_LEFT_OUT))
}

/// Taken back by putting back what was there.
pub const KIND: &str = "datapack";

/// Does it, if the server finds no mistake before.
pub fn change(call: &Call<'_>, change: Change<'_>) -> Result<Changed, Stop> {
    let _alone = alone()?;
    let Change {
        about,
        pack,
        comes,
        counts,
        own: written,
        named,
    } = change;
    let name = &pack.name;
    try_out(call, pack, comes.as_ref(), counts, &written)?;
    // Somebody may have been at it since it was looked at.
    if Pack::look(name)?.fact() != pack.fact() {
        return Err(Stop::Refused(format!(
            "Nothing has happened: the data pack {name} has changed just now. Look at it again."
        )));
    }
    let own = data_dir().map_err(failed)?;
    let own = own.canonicalize().map_err(|error| broken(name, &error))?;
    let all = folder()?;
    fs::create_dir_all(&all).map_err(|error| broken(name, &error))?;
    let disk = |path: &Path| Ok::<_, std::io::Error>(Dir::open(path)?.own()?.id);
    let is_one = disk(&own).and_then(|own| Ok(disk(&all)?.shares_disk(&own)));
    if !is_one.map_err(|error| broken(name, &error))? {
        return Err(Stop::refused(
            "Nothing has happened: the data packs lie on another disk than the folder of SoulMCP, so a \
             version cannot take the place of another in one step.",
        ));
    }
    let will_be = comes.as_ref().map(Coming::is_for_start).transpose()?;
    let is_for_start = will_be == Some(true) || for_start(pack.files.keys());
    let kept = call.can_undo_instead(
        New {
            about,
            how: How {
                kind: KIND.to_owned(),
                data: serde_json::json!({
                    "pack": name,
                    "was": pack.is_there(),
                    "on": counts,
                    "start": is_for_start,
                }),
            },
            kept_bytes: pack.is_there().then_some(pack.bytes),
        },
        &named,
    )?;
    let trial = Trial {
        pack: pack.path.clone(),
        kept: pack.is_there().then(|| kept.folder()),
        is_new: !pack.is_there(),
        undo: Some(kept.folder().with_extension("json")),
    };
    let coming = comes.as_ref().map(|coming| coming.path.as_path());
    trial
        .begin(&own, coming)
        .map_err(|error| broken(name, &error))?;
    let left_out = if counts || pack.is_on {
        try_it(call, &trial, &own, name, comes.is_some(), &written)?
    } else {
        Vec::new()
    };
    // Where this fails, the next start takes back what could stay.
    if let Err(error) = trial.succeeds(&own) {
        warn!(
            "the change of the data pack {name} counts, but that cannot be written down: {error}"
        );
    }
    Ok(Changed {
        undo: kept.has_happened(),
        left_out,
    })
}

/// Lets the server read it, and puts back what was there if it cannot. The check has found nothing,
/// but others can have changed something since. Answers what was left out.
fn try_it(
    call: &Call<'_>,
    trial: &Trial,
    own: &Path,
    name: &str,
    comes: bool,
    written: &Written,
) -> Result<Vec<String>, Stop> {
    let back = || {
        trial.put_back(own).map_err(|error| {
            Stop::Failed(format!(
                "The server cannot read the new version of the data pack {name}, and the old one cannot be put \
                 back: {error}. The next start of the server tries it again."
            ))
        })
    };
    let id = id(name);
    // By its name: one of this name can have been switched off once, and is not new then.
    let change = if comes {
        PackChange::Enable(&id)
    } else {
        PackChange::Reload
    };
    let end = match run(call, By::Call(change)) {
        Ok(end) => end,
        Err(stop) => {
            // It has not even begun.
            back()?;
            return Err(stop);
        }
    };
    let why = match end {
        End::Counts(problems) => {
            let own: Vec<_> = problems
                .iter()
                .filter(|problem| written.has(&id, problem))
                .collect();
            let is_on = !comes || on().is_ok_and(|on| on.contains(&id));
            if own.is_empty() && is_on {
                return Ok(left_out(call, &problems));
            }
            let why = if own.is_empty() {
                "the server has not taken it. Look at the format in its pack.mcmeta.".to_owned()
            } else {
                told(call, own.into_iter())
            };
            back()?;
            // It counts already, so the old version has to be read again.
            let again = run(call, By::Call(PackChange::Reload));
            if !matches!(again, Ok(End::Counts(_))) {
                return Err(Stop::Unclear(format!(
                    "The server could not read all of it: {why} The files are as before, but the server could \
                     not load them again. A person should run /reload and look at the log."
                )));
            }
            why
        }
        End::Fails(why) => {
            back()?;
            why
        }
        End::Unclear(why) => {
            // Where all stops, the next start puts it back.
            if !call.gate.is_over() {
                back()?;
            }
            return Err(Stop::Unclear(format!(
                "Whether the new version counts is not known: {why}. The files become what they were, and \
                 count at the latest from the next start on."
            )));
        }
    };
    Err(Stop::Failed(format!(
        "Nothing has changed: the server cannot read it, so the data pack {name} is as before. {why}"
    )))
}

/// The folder in which an entry keeps the old version.
pub fn kept(call: &Call<'_>, number: u64) -> PathBuf {
    call.gate.undos.folder(number).join(KEPT)
}
