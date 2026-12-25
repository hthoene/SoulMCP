//! Changes files of the server, one change at a time, each with its way back.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use soulkit_server::sdk::data_dir;
use soulmcp_core::files::put::{Coming, can_go, exchange};
use soulmcp_core::files::{Dir, Place, Rules};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{New, make_private};

use super::super::tick::failed;
use super::super::undo;
use super::super::worlds::extra::alone;
use super::{rules, wrong};

/// Where files lie until they come to their place, below the folder of SoulMCP.
const COMING: &str = "incoming";

static TURN: Mutex<()> = Mutex::new(());

/// A file of ours that will come somewhere. It is gone when this is, unless it has come.
#[derive(Debug)]
pub struct Staged {
    name: String,
}

/// The folder of such files. What an earlier run has left there goes first.
fn coming() -> Result<PathBuf, Stop> {
    static CLEARED: OnceLock<()> = OnceLock::new();
    let folder = data_dir().map_err(failed)?.join(COMING);
    let made = || -> io::Result<()> {
        if CLEARED.get().is_none() {
            match fs::remove_dir_all(&folder) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        make_private(&folder)?;
        let _ = CLEARED.set(());
        Ok(())
    };
    let _turn = turn();
    made().map_err(|error| broken(&folder, &error))?;
    Ok(folder)
}

fn broken(path: &Path, error: &io::Error) -> Stop {
    Stop::Failed(format!("{}: {error}.", path.display()))
}

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Staged {
    /// Makes one that `fill` writes, and brings it to the disk.
    pub fn new(fill: impl FnOnce(&mut File) -> Result<(), Stop>) -> Result<Self, Stop> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let name = NEXT.fetch_add(1, Relaxed).to_string();
        let path = coming()?.join(&name);
        let mut options = File::options();
        options.read(true).write(true).create_new(true);
        let mut file = options.open(&path).map_err(|error| broken(&path, &error))?;
        let staged = Self { name };
        fill(&mut file)?;
        file.sync_all().map_err(|error| broken(&path, &error))?;
        Ok(staged)
    }

    /// Opens it for reading.
    pub fn open(&self) -> Result<File, Stop> {
        let path = coming()?.join(&self.name);
        File::open(&path).map_err(|error| broken(&path, &error))
    }

    /// Lets something be done while it lies in its folder.
    pub fn comes<T>(&self, then: impl FnOnce(Coming<'_>) -> Result<T, Stop>) -> Result<T, Stop> {
        let folder = coming()?;
        let from = Dir::open(&folder).map_err(|error| broken(&folder, &error))?;
        let name = &self.name;
        then(Coming { from: &from, name })
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        // One that stays goes at the next start.
        if let Ok(folder) = data_dir() {
            let _ = fs::remove_file(folder.join(COMING).join(&self.name));
        }
    }
}

/// A change of files: something goes, something comes, or both.
#[derive(Debug)]
pub struct Change<'a> {
    /// What will have happened, as a sentence.
    pub about: String,
    /// What goes.
    pub gone: Option<&'a Place>,
    /// Its bytes.
    pub bytes: u64,
    /// What comes, and where to.
    pub comes: Option<(Coming<'a>, Place)>,
    /// Older things that may go for good for it.
    pub named: &'a [u64],
}

/// Takes the right to change files. If one of the places is in a world, nobody loads it meanwhile.
fn begin<'a>(
    call: &Call<'_>,
    places: impl Iterator<Item = &'a Place> + Clone,
) -> Result<(MutexGuard<'static, ()>, Option<MutexGuard<'static, ()>>), Stop> {
    let is_in = |rules: &Rules| {
        let mut worlds = rules.worlds.iter();
        worlds.any(|world| places.clone().any(|place| place.is_in(&world.spot)))
    };
    let before = rules(call)?;
    let alone = is_in(&before).then(alone).transpose()?;
    if alone.is_some() {
        // It may have been loaded since it was looked at.
        let now = rules(call)?;
        for place in places.clone() {
            now.may_change(place).map_err(wrong)?;
        }
    }
    let turn = turn();
    for place in places {
        if place.missing.is_empty() && place.folder.about(&place.name).ok() != place.about {
            let why = format!(
                "Nothing has happened: {} has changed just now. Look at it again.",
                place.shown
            );
            return Err(Stop::Refused(why));
        }
    }
    Ok((turn, alone))
}

/// Does it, and answers the number with which it is taken back.
pub fn change(call: &Call<'_>, change: Change<'_>) -> Result<u64, Stop> {
    let Change {
        about,
        gone,
        bytes,
        comes,
        named,
    } = change;
    let (coming, mut to) = comes.unzip();
    let _turn = begin(call, gone.into_iter().chain(&to))?;
    let undos = &call.gate.undos;
    let failed = |error: io::Error| Stop::Failed(format!("Nothing has happened: {error}."));
    if let Some(gone) = gone
        && !can_go(gone, undos.place().map_err(failed)?).map_err(failed)?
    {
        return Err(Stop::Refused(format!(
            "{} lies on another disk than the folder in which SoulMCP keeps what is deleted. Its \
             files can go one by one.",
            gone.shown
        )));
    }
    let folder = data_dir().map_err(super::failed)?.join(COMING);
    make_private(&folder).map_err(failed)?;
    let aside = Dir::open(&folder).map_err(failed)?;
    let kept = call.can_undo_instead(
        New {
            about,
            how: undo::files(gone, to.as_ref()),
            kept_bytes: gone.is_some().then_some(bytes),
        },
        named,
    )?;
    if let Some(to) = &mut to {
        to.make_folders().map_err(failed)?;
    }
    let comes = coming.zip(to.as_ref());
    let done = exchange(gone, &kept.folder(), &aside, comes, &mut |_| {});
    done.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => {
            Stop::refused("Nothing has happened: there is something else at this place by now.")
        }
        _ => failed(error),
    })?;
    Ok(kept.has_happened())
}

/// Gives something another place.
pub fn rename(call: &Call<'_>, new: New, from: &Place, mut to: Place) -> Result<u64, Stop> {
    let _turn = begin(call, [from, &to].into_iter())?;
    let failed = |error: io::Error| Stop::Failed(format!("Nothing has happened: {error}."));
    let kept = call.can_undo(new)?;
    to.make_folders().map_err(failed)?;
    let coming = Coming {
        from: &from.folder,
        name: &from.name,
    };
    let done = exchange(
        None,
        &kept.folder(),
        &from.folder,
        Some((coming, &to)),
        &mut |_| {},
    );
    done.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => Stop::Refused(format!(
            "Nothing has happened: there is something at {} already.",
            to.shown
        )),
        io::ErrorKind::CrossesDevices | io::ErrorKind::IsADirectory => Stop::Refused(format!(
            "Nothing has happened: {} lies on another disk, and a folder cannot go there in one step.",
            to.shown
        )),
        _ => failed(error),
    })?;
    // The new place knows of it; the old one has to forget it, too.
    let _ = from.folder.sync();
    Ok(kept.has_happened())
}
