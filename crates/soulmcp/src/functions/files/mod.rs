//! The files of the server. Where a path leads and what a key may do there decides
//! `soulmcp_core::files`; here it is put together from what the server knows.

pub mod change;
mod delete;
mod list;
mod moves;
mod read;
mod search;
pub mod text;
mod write;

use std::collections::BTreeMap;
use std::hash::BuildHasher as _;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::LazyLock;

use soulkit_server::sdk::{World, data_dir};
use soulkit_server::worlds::usual_name;
use soulmcp_core::files::mask::Mask;
use soulmcp_core::files::rules::{Ground, is_of_player};
use soulmcp_core::files::{About, Dir, Kind, Place, Rules, Spot, Wrong};
use soulmcp_core::gate::Call;
use soulmcp_core::lock::Lock;
use soulmcp_core::node::FILES;
use soulmcp_core::time;
use soulmcp_core::told::Stop;
use soulmcp_core::worlds::{on_disk, size};

use super::Entry;
use super::places::{is_in_use, is_loaded};
use super::tick::failed;
use super::worlds::extra::{self, server};

pub use change::change;

pub const GROUP: &[Entry] = &[
    Entry::of::<delete::Delete>(),
    Entry::of::<list::List>(),
    Entry::of::<moves::Move>(),
    Entry::of::<read::Read>(),
    Entry::of::<search::Search>(),
    Entry::of::<write::Write>(),
];

/// Bytes of a file that is changed as a text.
const MOST_TEXT: u64 = 4 << 20;

/// What the agent is told when a path leads nowhere.
#[allow(clippy::needless_pass_by_value, reason = "`map_err` gives it away")]
pub fn wrong(wrong: Wrong) -> Stop {
    let why = wrong.to_string();
    match wrong {
        Wrong::Failed(..) => Stop::Failed(why),
        _ => Stop::Refused(why),
    }
}

/// What the key of a call may do with files, as things are now.
pub fn rules(call: &Call<'_>) -> Result<Rules, Stop> {
    let view = call.view;
    // Whoever types a command on the server has its files anyway.
    let is_open = |lock| call.is_by_person() || view.is_lifted(lock);
    let gone = || Stop::refused("The folder of the server cannot be read.");
    let server = server()?;
    let roots = call.settings().files.roots.clone().into_iter();
    let roots = roots.filter(|(name, _)| view.rights.allow(&format!("{FILES}{name}")));
    let sees_private = call.is_by_person() || view.rights.sees_private();
    Ok(Rules {
        worlds: grounds(call, &server)?,
        logs: Spot::of(&server.join("logs")),
        server: Spot::of(&server).ok_or_else(gone)?,
        // One that is not there opens nothing.
        roots: roots
            .filter_map(|(_, path)| Spot::of(path.as_ref()))
            .collect(),
        goes_outside: is_open(Lock::Outside),
        own: Spot::of(&data_dir().map_err(failed)?).ok_or_else(gone)?,
        sees_own: is_open(Lock::OwnFolder),
        writes_loaded: is_open(Lock::LoadedWorlds),
        sees_secrets: is_open(Lock::Secrets),
        fills_packs: call.is_by_person(),
        reads_logs: sees_private && view.function("chat.read").is_some(),
    })
}

/// The folders of the worlds, loaded or not. The dimensions of the main world can share one: then it
/// is open if all of them are.
fn grounds(call: &Call<'_>, server: &std::path::Path) -> Result<Vec<Ground>, Stop> {
    let main = World::find(extra::MAIN).and_then(|world| world.folder());
    let on_disk = on_disk(server, &main.map_err(failed)?).into_iter();
    let mut all: BTreeMap<PathBuf, (String, bool, bool)> = on_disk
        .map(|(name, folder)| {
            let is_open = call.view.rights.may_touch(&name);
            (folder, (name, is_open, false))
        })
        .collect();
    for world in World::all().map_err(failed)? {
        let (Some(name), Ok(folder)) = (usual_name(world), world.folder()) else {
            continue;
        };
        let is_open = call.view.rights.may_touch(&name);
        let ground = all.entry(folder.into()).or_insert((name, true, false));
        ground.1 &= is_open;
        ground.2 |= is_loaded(world) || world.dimension().is_ok_and(|id| is_in_use(&id));
    }
    let ground = |(folder, (name, is_open, is_loaded)): (PathBuf, _)| {
        Some(Ground {
            name,
            spot: Spot::of(&server.join(folder))?,
            is_open,
            is_loaded,
        })
    };
    Ok(all.into_iter().filter_map(ground).collect())
}

/// What hides in a file with this name what the key does not see. Each one has seen nothing yet.
pub fn mask<'a>(call: &'a Call<'_>, rules: &'a Rules, name: &'a str) -> impl Fn() -> Mask + 'a {
    move || Mask::new(name, rules.sees_secrets, call.view.rights.sees_private())
}

/// The content of a text file, and what it was then.
pub fn content(folder: &Dir, name: &str) -> Result<(String, About), Stop> {
    let broken = |error| Stop::Failed(format!("{name}: {error}."));
    let (file, about) = folder.file(name).map_err(broken)?;
    if about.size > MOST_TEXT {
        return Err(Stop::Refused(format!(
            "{name} is too large to be changed as a text: {} MB, and at most {} are possible.",
            about.size.div_ceil(1 << 20),
            MOST_TEXT >> 20
        )));
    }
    let mut text = Vec::new();
    file.take(MOST_TEXT + 1)
        .read_to_end(&mut text)
        .map_err(broken)?;
    let text = String::from_utf8(text)
        .ok()
        .filter(|text| !text.contains('\0'));
    let text = text.ok_or_else(|| {
        Stop::Refused(format!(
            "{name} is no text in UTF-8. It can be moved and deleted, not changed."
        ))
    })?;
    Ok((text, about))
}

/// The bytes of something with everything in it.
pub fn size_of(place: &Place) -> Result<u64, Stop> {
    if place.is(Kind::Folder) {
        let bytes = size(place.path());
        bytes.map_err(|error| Stop::Failed(format!("{}: {error}.", place.shown)))
    } else {
        Ok(place.about.as_ref().map_or(0, |about| about.size))
    }
}

/// Marks a file as it is now. It tells nothing of what is in it, and counts until the server ends.
pub fn version(about: &About) -> String {
    static HASH: LazyLock<std::hash::RandomState> = LazyLock::new(Default::default);
    format!("{:016x}", HASH.hash_one((about.modified, about.size)))
}

/// When a file was changed. That of a player tells when they were there, so it is only the day.
pub fn changed(call: &Call<'_>, name: &str, about: &About) -> String {
    if is_of_player(name) && !call.view.rights.sees_private() {
        time::day(about.seconds())
    } else {
        time::text(about.seconds())
    }
}

/// Refuses settings that only the console changes.
pub fn guarded(names: &[String]) -> Result<(), Stop> {
    if names.is_empty() {
        return Ok(());
    }
    Err(Stop::Refused(format!(
        "Nothing has happened. This would change {}, which only a person does, or a key whose owner \
         has lifted that on the console: soulmcp key unlock <key> server-settings",
        names.join(", ")
    )))
}

/// Whether the key may change what is behind the lock `server-settings`.
pub fn may_guarded(call: &Call<'_>) -> bool {
    call.is_by_person() || call.view.is_lifted(Lock::ServerSettings)
}
