//! Extra worlds as a whole: finding them on the disk, loading and unloading them, and moving their
//! folders.
//!
//! The server does all of that between ticks and says little of it. So whoever changes something here
//! waits until it can be seen, and one at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, io};

use soulkit_server::sdk::abi::worlds::{environment, world_create_flag, world_flag};
use soulkit_server::sdk::{NewWorld, Player, World, data_dir};
use soulkit_server::worlds::usual_name;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::sync;
use soulmcp_core::worlds::{in_settings, on_disk};

use super::super::places::{self, is_in_use, is_loaded, key};
use super::super::players::Known;
use super::super::tick::{Awake, between_ticks, failed, look};
use crate::heard;

/// The main world.
pub const MAIN: &str = "minecraft:overworld";
/// Between two looks at the server.
const PAUSE: Duration = Duration::from_millis(50);
/// How long players may take to leave a world.
const LEAVING: Duration = Duration::from_secs(10);
/// How long the server may take until it begins to unload a world. If it refuses, it only tells its
/// own log.
const BEGINNING: Duration = Duration::from_secs(10);
/// How long it may take to load a world, or to write what is new in one.
const WORKING: Duration = Duration::from_secs(300);

static BUSY: Mutex<()> = Mutex::new(());

/// Takes the right to load, unload and move worlds, which only one has at a time.
pub fn alone() -> Result<MutexGuard<'static, ()>, Stop> {
    match BUSY.try_lock() {
        Ok(alone) => Ok(alone),
        Err(TryLockError::Poisoned(alone)) => Ok(alone.into_inner()),
        Err(TryLockError::WouldBlock) => Err(Stop::refused(
            "Another world is being loaded, unloaded or deleted. Try again when that is done.",
        )),
    }
}

/// A world beside the main one, loaded or not.
#[derive(Clone, Debug)]
pub struct Extra {
    /// What other functions call it.
    pub name: String,
    /// Its id.
    pub id: String,
    /// Its folder, below that of the server.
    pub folder: PathBuf,
    /// The world while it is loaded.
    pub world: Option<World>,
    /// Its environment, if the server has said it.
    pub environment: Option<u32>,
}

/// The folder of the server.
pub fn server() -> Result<PathBuf, Stop> {
    let own = data_dir().map_err(failed)?;
    let own = fs::canonicalize(&own).map_err(|error| broken(&own, &error))?;
    let server = own.parent().and_then(Path::parent);
    let server = server.ok_or_else(|| Stop::refused("The folder of the server is unknown."))?;
    Ok(server.to_owned())
}

fn broken(folder: &Path, error: &io::Error) -> Stop {
    Stop::Failed(format!("{}: {error}.", folder.display()))
}

/// The extra worlds a key may touch, by their ids, with those that are only on the disk.
pub fn all(call: &Call<'_>) -> Result<BTreeMap<String, Extra>, Stop> {
    let main = World::find(MAIN).and_then(|world| world.folder());
    let on_disk = on_disk(&server()?, &main.map_err(failed)?);
    let on_disk = on_disk.into_iter().map(|(name, folder)| {
        let extra = Extra {
            id: format!("minecraft:{}", name.to_ascii_lowercase()),
            name,
            folder,
            world: None,
            environment: None,
        };
        (extra.id.clone(), extra)
    });
    let mut all: BTreeMap<_, _> = on_disk.collect();
    for world in World::all().map_err(failed)? {
        let Some(extra) = known(world) else {
            continue;
        };
        // The server still knows a world that is gone from the disk, or comes from elsewhere.
        if extra.world.is_some() || all.contains_key(&extra.id) {
            all.insert(extra.id.clone(), extra);
        }
    }
    all.retain(|_, extra| call.view.rights.may_touch(&extra.name));
    Ok(all)
}

/// What the server says of an extra world; nothing of the dimensions of the main world.
fn known(world: World) -> Option<Extra> {
    let mut about = None;
    let info = world.info(|info| about = Some((info.flags, info.environment)));
    info.ok()?;
    let (flags, environment) = about?;
    if flags & world_flag::EXTRA == 0 {
        return None;
    }
    Some(Extra {
        name: usual_name(world)?,
        id: world.dimension().ok()?,
        folder: world.folder().ok()?.into(),
        world: (flags & world_flag::LOADED != 0).then_some(world),
        environment: Some(environment),
    })
}

/// The extra world with this name or id.
pub fn find(call: &Call<'_>, name: &str) -> Result<Extra, Stop> {
    if places::find(call, Some(name)).is_ok_and(|(world, _)| known(world).is_none()) {
        let why = format!("{name} belongs to the main world. That is always loaded, and stays.");
        return Err(Stop::Refused(why));
    }
    let mut all = all(call)?;
    let found = all.values().find(|extra| {
        extra.id == name || extra.id == format!("minecraft:{name}") || extra.name == name
    });
    if let Some(id) = found.map(|extra| extra.id.clone())
        && let Some(extra) = all.remove(&id)
    {
        return Ok(extra);
    }
    let names: Vec<_> = all.into_values().map(|extra| extra.name).collect();
    Err(Stop::Refused(if names.is_empty() {
        format!("There is no world {name}, and none at all beside the main world.")
    } else {
        format!(
            "There is no world {name} beside the main world. There is: {}.",
            names.join(", ")
        )
    }))
}

/// Refuses a world the settings of the server load at each start: deleted, it would come back empty.
pub fn is_free(extra: &Extra) -> Result<(), Stop> {
    let names = in_settings(&server()?);
    let names = names.map_err(|error| broken(Path::new("soulshale.toml"), &error))?;
    if names
        .iter()
        .any(|name| extra.id.strip_prefix("minecraft:") == Some(name))
    {
        let why = format!(
            "The server makes {} at each start, since [extra-worlds] in its soulshale.toml names it. \
             A person has to take it out there first.",
            extra.name
        );
        return Err(Stop::Refused(why));
    }
    Ok(())
}

/// The loaded world with an id.
fn loaded(id: &str) -> Option<World> {
    let mut all = World::all().unwrap_or_default().into_iter();
    all.find(|world| world.dimension().is_ok_and(|own| own == id) && is_loaded(*world))
}

/// The players in a world.
pub fn players(world: World) -> Vec<Known> {
    let all = Player::positions().unwrap_or_default().into_iter();
    let inside = all.filter(|at| key(at.world) == key(world.0));
    inside
        .map(|at| Player::new(at.player))
        .filter_map(|player| {
            let (id, name) = (player.uuid(), player.name().ok()?);
            Some(Known { id, name })
        })
        .collect()
}

/// Sends everybody in a world to where the main world begins, and answers who that was.
fn empty(call: &Call<'_>, world: World) -> Result<Vec<String>, Stop> {
    let mut sent = BTreeSet::new();
    if players(world).is_empty() {
        return Ok(Vec::new());
    }
    let main = World::find(MAIN).map_err(failed)?;
    let spawn = look(call, main, |_, world| world.spawn_point())?;
    let end = Instant::now() + LEAVING;
    loop {
        let inside = players(world);
        if inside.is_empty() {
            return Ok(sent.into_iter().collect());
        }
        if call.gate.is_over() || Instant::now() > end {
            let names: Vec<_> = inside.into_iter().map(|who| who.name).collect();
            let why = format!(
                "These players cannot leave the world: {}.",
                names.join(", ")
            );
            return Err(Stop::Refused(why));
        }
        for Known { id, name } in inside {
            // Whoever has gone at this moment is not inside either.
            if Player::new(id).move_to(&spawn).is_ok() {
                sent.insert(name);
            }
        }
        // A player changes the world between two ticks.
        thread::sleep(PAUSE * 4);
    }
}

/// Unloads a world and waits until all of it is written and nothing of it is open any more. Answers which players had to
/// leave it.
pub fn unload(call: &Call<'_>, extra: &Extra, world: World) -> Result<Vec<String>, Stop> {
    let _awake = Awake::hold()?;
    let sent = empty(call, world)?;
    heard::ask_again(&extra.id);
    world.unload(true).map_err(failed)?;
    let start = Instant::now();
    let mut has_left = false;
    while is_in_use(&extra.id) {
        let is_there = is_loaded(world);
        if has_left && is_there {
            let why = "The server keeps the world, since it could not write all of it. Its console says why.";
            return Err(Stop::refused(why));
        }
        has_left |= !is_there;
        let said = heard::unloading(&extra.id);
        if said.as_ref().is_some_and(|said| said.is_cancelled) {
            return Err(Stop::refused(
                "Another plugin does not let the world be unloaded.",
            ));
        }
        if said.is_none() && start.elapsed() > BEGINNING {
            let why = "The server does not unload the world. Its console says why.";
            return Err(Stop::refused(why));
        }
        if call.gate.is_over() || start.elapsed() > WORKING {
            return Err(Stop::Unclear(
                "The server still unloads the world.".to_owned(),
            ));
        }
        thread::sleep(PAUSE);
    }
    Ok(sent)
}

/// Loads a world that is on the disk, and waits until it is there.
pub fn load(call: &Call<'_>, extra: &Extra) -> Result<World, Stop> {
    let _awake = Awake::hold()?;
    let name = if let Some(said) = heard::unloading(&extra.id) {
        said.folder
    } else if extra.id.starts_with("minecraft:") {
        let name = extra.folder.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    } else {
        extra.id.clone()
    };
    let environment = extra
        .environment
        .filter(|kind| *kind <= environment::THE_END);
    // What it is, its files say. The environment only decides where files of another server hold
    // several.
    let new = NewWorld::new(&name).environment(environment.unwrap_or(environment::NORMAL));
    new.flags(world_create_flag::EXISTING)
        .create()
        .map_err(failed)?;
    let start = Instant::now();
    loop {
        if let Some(world) = loaded(&extra.id) {
            return Ok(world);
        }
        if call.gate.is_over() || start.elapsed() > WORKING {
            let why = "The world is not loaded yet. The console of the server says more.";
            return Err(Stop::Unclear(why.to_owned()));
        }
        thread::sleep(PAUSE);
    }
}

/// Moves the folder of a world that is not loaded, in one step between two ticks. Either it lies in
/// its new place afterwards, or nothing has happened.
pub fn move_folder(call: &Call<'_>, id: &str, from: &Path, to: &Path) -> Result<(), Stop> {
    let (own, start, end) = (id.to_owned(), from.to_owned(), to.to_owned());
    // Neither a backup nor a loading world gets in between here.
    let moved = between_ticks(call, move || {
        if heard::is_backup_running() {
            Err("A backup is running.".to_owned())
        } else if is_in_use(&own) {
            Err("The server has the world open again, or still writes it.".to_owned())
        } else if end.exists() {
            Err(format!("There is something at {} already.", end.display()))
        } else {
            fs::rename(&start, &end).map_err(|error| format!("{}: {error}.", start.display()))
        }
    })?;
    moved.map_err(Stop::Refused)?;
    for folder in [to, from].into_iter().filter_map(Path::parent) {
        // The world is whole in its new place already. Without this a loss of power could put it
        // back into the old one, whole as well.
        let _ = sync(folder);
    }
    Ok(())
}

/// Another loaded world whose folder lies in that of this one.
pub fn inside(extra: &Extra) -> Option<String> {
    let mut all = World::all()
        .unwrap_or_default()
        .into_iter()
        .filter_map(known);
    let other = all.find(|other| {
        other.world.is_some() && other.id != extra.id && other.folder.starts_with(&extra.folder)
    });
    Some(other?.name)
}
