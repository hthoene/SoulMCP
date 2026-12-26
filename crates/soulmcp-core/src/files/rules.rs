//! Which files a key may see, read and change. What is kept from all keys are
//! [locks](crate::lock), which the owner of the server can lift for one.

use std::path::{Path, PathBuf};

use super::dir::Dir;
use super::options;
use super::place::{Place, Spot, Wrong, is_name};

/// The settings of the server, in its folder.
pub const SETTINGS: &str = "soulshale.toml";
/// A file that is being written, in the folder it belongs in. Whoever finds one was cut off.
pub(super) const PART: &str = ".soulmcp.part";
/// Ends of the names of programs.
const PROGRAMS: [&str; 8] = ["jar", "soul", "wasm", "so", "dll", "dylib", "exe", "class"];
/// Ends of the names of files that are nothing but a secret.
const SECRET: [&str; 9] = [
    "key", "pem", "p12", "pfx", "jks", "keystore", "kdbx", "secret", "ppk",
];

/// The folder of a world.
#[derive(Clone, Debug)]
pub struct Ground {
    /// The name of the world.
    pub name: String,
    /// Where it is.
    pub spot: Spot,
    /// Whether the key may touch the world.
    pub is_open: bool,
    /// Whether the server has it loaded and writes its files.
    pub is_loaded: bool,
}

/// What a key may do with files.
#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a lock or a right of its own"
)]
pub struct Rules {
    /// The folder of the server.
    pub server: Spot,
    /// Other folders the key may enter, by their full paths.
    pub roots: Vec<Spot>,
    /// Whether it may go everywhere.
    pub goes_outside: bool,
    /// The folder with the logs of the server, if there is one.
    pub logs: Option<Spot>,
    /// The folder of SoulMCP.
    pub own: Spot,
    /// Whether that is a folder like others for it.
    pub sees_own: bool,
    /// The worlds.
    pub worlds: Vec<Ground>,
    /// Whether it may write files of loaded worlds.
    pub writes_loaded: bool,
    /// Whether it sees secrets as they are.
    pub sees_secrets: bool,
    /// Whether it may know of the log all there is in it.
    pub reads_logs: bool,
    /// Whether it may bring files into data packs without datapacks.write, which looks at them.
    pub fills_packs: bool,
}

/// The folder of data packs, below that of a world.
const PACKS: &str = "datapacks";

/// Ends of the names of copies people and programs keep beside a file.
const COPIES: [&str; 8] = [
    ".bak", ".backup", ".old", ".orig", ".save", ".tmp", ".swp", "~",
];

/// The name of the file that one is a copy of, in small letters: `config.toml` for
/// `Config.toml.bak`.
pub fn original(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    let mut own = name.as_str();
    while let Some(shorter) = COPIES.iter().find_map(|end| own.strip_suffix(end)) {
        own = shorter;
    }
    own.to_owned()
}

fn end(name: &str) -> String {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    end.to_ascii_lowercase()
}

/// Whether a file is a program by its name.
pub fn is_program(name: &str) -> bool {
    PROGRAMS.contains(&end(name).as_str())
}

/// Whether a file is nothing but a secret by its name.
pub fn is_secret_file(name: &str) -> bool {
    let name = original(name);
    let is_login = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(&name.as_str());
    let is_known = [".env", ".netrc", ".pgpass", ".git-credentials"].contains(&name.as_str());
    is_login || is_known || name.starts_with(".env.") || SECRET.contains(&end(&name).as_str())
}

/// Whether a name is that of a player, by their id.
pub fn is_of_player(name: &str) -> bool {
    let id = name.split('.').next().unwrap_or_default();
    let digits = id.chars().filter(char::is_ascii_hexdigit).count();
    digits == 32 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

impl Rules {
    /// Where a path of an agent leads. One that begins at the top counts if it leads into a folder
    /// that is open.
    pub fn find(&self, path: &str, follows: bool) -> Result<Place, Wrong> {
        let path = path.trim().replace('\\', "/");
        let full = Path::new(&path);
        let place = if full.is_absolute() || full.has_root() {
            let mut all = std::iter::once(&self.server).chain(&self.roots);
            let found = all.find_map(|spot| Some((spot, full.strip_prefix(spot.path()).ok()?)));
            let (root, below): (PathBuf, _) = match found {
                Some((spot, below)) => (spot.path().to_owned(), below.to_owned()),
                None if self.goes_outside => {
                    let root = full.ancestors().last().unwrap_or(full);
                    let below = full.strip_prefix(root).unwrap_or(full);
                    (root.to_owned(), below.to_owned())
                }
                None => return Err(Wrong::Outside),
            };
            let below = below.to_str().ok_or(Wrong::Outside)?;
            let place = Place::find(&root, below, follows);
            // Only what is in the folder of the server has a short path.
            place.map(|mut place| {
                if root != self.server.path() {
                    place.shown = place.path().display().to_string();
                }
                place
            })
        } else {
            match Place::find(self.server.path(), &path, follows) {
                // A link to somewhere else that is open to the key.
                Err(Wrong::Outside) if self.goes_outside || !self.roots.is_empty() => {
                    let real = self.server.path().join(&path).canonicalize();
                    let real = real.map_err(|_| Wrong::Outside)?;
                    if real.starts_with(self.server.path()) {
                        return Err(Wrong::Outside);
                    }
                    self.find(real.to_str().ok_or(Wrong::Outside)?, follows)
                }
                place => place,
            }
        }?;
        self.may_see(&place)?;
        Ok(place)
    }

    /// The same for something that has to be there.
    pub fn there(&self, path: &str, follows: bool) -> Result<Place, Wrong> {
        let place = self.find(path, follows)?;
        if place.about.is_none() {
            return Err(Wrong::Missing(place.shown));
        }
        Ok(place)
    }

    fn may_see(&self, place: &Place) -> Result<(), Wrong> {
        // It does not say that there is something. One that is being written has another name than
        // the file it becomes, which says what in it is hidden.
        if place.name == PART {
            return Err(Wrong::Missing(place.shown.clone()));
        }
        if !self.sees_own && place.is_in(&self.own) {
            return Err(Wrong::Missing(place.shown.clone()));
        }
        // A world can lie in the folder of another one: the innermost counts.
        let inside = self.worlds.iter().filter(|world| place.is_in(&world.spot));
        let inside = inside.max_by_key(|world| world.spot.path().as_os_str().len());
        if let Some(world) = inside.filter(|world| !world.is_open) {
            let why = format!("Your key may not touch the world {}.", world.name);
            return Err(Wrong::Refused(why));
        }
        Ok(())
    }

    /// Whether something in a folder is there for the key.
    pub fn shows(&self, folder: &Place, name: &str) -> bool {
        let is_own = || {
            let path = folder.path().join(name);
            path == self.own.path()
                || Spot::of(&path).is_some_and(|it| it.path() == self.own.path())
        };
        name != PART && (self.sees_own || !folder.holds(&self.own) || !is_own())
    }

    /// Whether the key may read a file.
    pub fn may_read(&self, place: &Place) -> Result<(), Wrong> {
        self.may_see(place)?;
        if !self.sees_secrets && is_secret_file(&place.name) {
            return Err(Wrong::Refused(format!(
                "{} is nothing but a secret, which your key does not see. A person can look it up, or \
                 lift that on the console: soulmcp key unlock <key> secrets",
                place.shown
            )));
        }
        if !self.reads_logs && self.logs.as_ref().is_some_and(|logs| place.is_in(logs)) {
            return Err(Wrong::Refused(
                "log.read reads the log, without what is private in it.".to_owned(),
            ));
        }
        Ok(())
    }

    /// Whether the key may write a file, make one, or take one away.
    pub fn may_change(&self, place: &Place) -> Result<(), Wrong> {
        self.may_see(place)?;
        if place.name.is_empty() {
            let why = "This folder itself stays as it is; name something in it.";
            return Err(Wrong::Refused(why.to_owned()));
        }
        if !self.writes_loaded
            && let Some(name) = self.loaded(place)
        {
            return Err(Wrong::Refused(format!(
                "This belongs to the world {name}, which is loaded: the server would write over it. \
                 Unload it first with worlds.load, or change it with worlds.set."
            )));
        }
        if place.about.is_none() {
            let mut names = place.missing.iter().chain([&place.name]);
            if let Some(name) = names.find(|name| !is_name(name)) {
                return Err(Wrong::Name(name.clone()));
            }
        }
        Ok(())
    }

    /// Whether the key may bring something to a place, or change it there.
    pub fn may_fill(&self, place: &Place) -> Result<(), Wrong> {
        self.may_change(place)?;
        let mut names = place.path().components();
        let is_pack = names.any(|name| name.as_os_str().eq_ignore_ascii_case(PACKS));
        if is_pack && !self.fills_packs {
            return Err(Wrong::Refused(format!(
                "{} belongs to data packs, whose functions run as the server. datapacks.write writes \
                 their files and looks whether they work.",
                place.shown
            )));
        }
        Ok(())
    }

    /// The loaded world whose files something belongs to. Data packs are only read by the server.
    pub fn loaded(&self, place: &Place) -> Option<&str> {
        let mut loaded = self.worlds.iter().filter(|world| world.is_loaded);
        let world = loaded.find(|world| {
            let packs = world.spot.path().join("datapacks");
            place.is_in(&world.spot) && !(place.path().starts_with(&packs) && place.path() != packs)
        });
        world.map(|world| world.name.as_str())
    }

    /// Whether the key may take something away as a whole, which may be a folder.
    pub fn may_take(&self, place: &Place) -> Result<(), Wrong> {
        self.may_change(place)?;
        // Our own programs and files, and those of the worlds, would go along.
        if place.holds(&self.own) {
            let why = format!("SoulMCP itself works in {}.", place.shown);
            return Err(Wrong::Refused(why));
        }
        if let Some(world) = self.worlds.iter().find(|world| place.holds(&world.spot)) {
            return Err(Wrong::Refused(format!(
                "This is the folder of the world {}, or has it in it. worlds.delete deletes a world.",
                world.name
            )));
        }
        Ok(())
    }

    /// Whether the key may give something another place. What it may not read stays where that is
    /// known.
    pub fn may_move(&self, place: &Place) -> Result<(), Wrong> {
        self.may_take(place)?;
        self.may_read(place)?;
        if !self.reads_logs && self.logs.as_ref().is_some_and(|logs| place.holds(logs)) {
            return Err(Wrong::Refused("The log stays where it is.".to_owned()));
        }
        Ok(())
    }

    /// Which file with settings of the server it is, by whatever name or link.
    pub fn settings(&self, place: &Place) -> Option<options::File> {
        options::File::ALL.into_iter().find(|file| {
            let path = self.server.path().join(file.name());
            place.path() == path || Self::is_same(place, &path)
        })
    }

    /// Whether a place is what a path of the server leads to.
    fn is_same(place: &Place, path: &Path) -> bool {
        let real = || {
            let real = path.canonicalize().ok()?;
            let folder = Dir::open(real.parent()?).ok()?;
            Some(folder.about(real.file_name()?.to_str()?).ok()?.id)
        };
        let own = place.about.as_ref().map(|about| &about.id);
        own.is_some_and(|own| real().as_ref() == Some(own))
    }
}
