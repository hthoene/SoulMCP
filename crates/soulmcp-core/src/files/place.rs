//! Where a path leads: resolved name by name from a folder that is held open. A link is followed
//! only as long as it stays below that folder.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

use super::dir::{About, Dir, Id, Kind};
use crate::hide::is_invisible;

/// Links in one path that are followed.
const MOST_LINKS: u32 = 32;
/// Letters of a name somebody gives to something new.
const MOST_LETTERS: usize = 120;

/// Why a path leads nowhere, or not for this key.
#[derive(Debug)]
pub enum Wrong {
    /// There is nothing.
    Missing(String),
    /// It goes up with `..`.
    Upwards,
    /// It leads out of the folders that are open.
    Outside,
    /// Something in the middle of it is no folder.
    NoFolder(String),
    /// Links lead in a circle.
    Circle,
    /// A name for something new that does not fit.
    Name(String),
    /// Not for this key, and why.
    Refused(String),
    /// The system.
    Failed(String, io::Error),
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(f, "There is no {path}. files.list shows what there is."),
            Self::Upwards => f.write_str("A path may not have .. in it."),
            Self::Outside => f.write_str(
                "This path leads out of the folder of the server. Paths begin there, such as \
                 plugins/Shop/config.yml. The owner can open other folders with files.roots in the \
                 settings of SoulMCP, or all on the console: soulmcp key unlock <key> outside",
            ),
            Self::NoFolder(path) => write!(f, "{path} is no folder."),
            Self::Circle => f.write_str("The links in this path lead in a circle."),
            Self::Name(name) => write!(
                f,
                "\"{}\" is no name for something new: letters, digits and simple signs, \
                 {MOST_LETTERS} at most.",
                name.escape_debug()
            ),
            Self::Refused(why) => f.write_str(why),
            Self::Failed(path, error) => write!(f, "{path}: {error}."),
        }
    }
}

/// A folder that rules speak of, such as that of a world.
#[derive(Clone, Debug)]
pub struct Spot {
    path: PathBuf,
    /// Which one it is, followed by the folders above it.
    ids: Vec<Id>,
}

impl Spot {
    /// The folder at a path of ours, if there is one.
    pub fn of(path: &Path) -> Option<Self> {
        let path = path.canonicalize().ok()?;
        let id = |path: &Path| Some(Dir::open(path).ok()?.own().ok()?.id);
        let mut ids = vec![id(&path)?];
        ids.extend(path.ancestors().skip(1).map_while(id));
        Some(Self { path, ids })
    }

    /// Its full path without links.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Where a path leads. The folder it is in is held open, so whatever is done there happens at the
/// place that was looked at.
#[derive(Debug)]
pub struct Place {
    /// The folder it is in, or the lowest one there is.
    pub folder: Dir,
    /// Its name there. Empty for the folder everything begins at.
    pub name: String,
    /// What is there now, if anything.
    pub about: Option<About>,
    /// Folders that have to be made first for something new.
    pub missing: Vec<String>,
    /// How agents write it.
    pub shown: String,
    path: PathBuf,
    /// Which folders lie on the way.
    ids: Vec<Id>,
}

/// Whether something new may be called like this. People read such names in questions.
pub fn is_name(name: &str) -> bool {
    let is_fine = |c: char| {
        !is_invisible(c)
            && (c == ' ' || !c.is_whitespace())
            && !"\"«»§\\/:*?<>|\u{fffd}".contains(c)
    };
    !name.is_empty()
        && name.chars().count() <= MOST_LETTERS
        && name.chars().all(is_fine)
        && name.trim() == name
        && !name.ends_with('.')
}

impl Place {
    /// Follows a path below `root`, a full path without links. Its last name is followed, too, if
    /// it is a link and `follows`.
    pub fn find(root: &Path, path: &str, follows: bool) -> Result<Self, Wrong> {
        let failed = |error| Wrong::Failed(path.to_owned(), error);
        let first = Dir::open(root).map_err(failed)?;
        let mut open = vec![(first.own().map_err(failed)?.id, first)];
        let mut names: Vec<String> = Vec::new();
        let mut ahead: VecDeque<String> = VecDeque::new();
        for name in path.split('/').filter(|name| !["", "."].contains(name)) {
            if name == ".." {
                return Err(Wrong::Upwards);
            }
            // On Windows it would name a part of a file or another disk.
            // It also leaves out dots and spaces at the end of one.
            let is_odd = |name: &str| name.contains([':', '\\']) || name.ends_with(['.', ' ']);
            if name.contains('\0') || cfg!(windows) && is_odd(name) {
                return Err(Wrong::Name(name.to_owned()));
            }
            ahead.push_back(name.to_owned());
        }
        let (mut links, mut missing) = (0, Vec::new());
        let (mut last, mut about) = (String::new(), None);
        while let Some(name) = ahead.pop_front() {
            let Some((_, folder)) = open.last() else {
                return Err(Wrong::Outside);
            };
            if name == ".." {
                // Only links have it here.
                open.pop();
                names.pop();
                if open.is_empty() {
                    return Err(Wrong::Outside);
                }
                continue;
            }
            let found = match folder.about(&name) {
                Ok(found) => found,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    missing.push(name);
                    missing.extend(ahead.drain(..));
                    if missing.iter().any(|name| name == "..") {
                        return Err(Wrong::Missing(path.to_owned()));
                    }
                    last = missing.pop().unwrap_or_default();
                    break;
                }
                Err(error) => return Err(failed(error)),
            };
            let name = folder.real_name(&name).map_err(failed)?.unwrap_or(name);
            let is_last = ahead.is_empty();
            match found.kind {
                Kind::Link if !is_last || follows => {
                    links += 1;
                    if links > MOST_LINKS {
                        return Err(Wrong::Circle);
                    }
                    let mut target = folder.link(&name).map_err(failed)?;
                    if target.is_absolute() || target.has_root() {
                        let below = target.strip_prefix(root).map_err(|_| Wrong::Outside)?;
                        target = below.to_owned();
                        open.truncate(1);
                        names.clear();
                    }
                    for part in target.components().rev() {
                        match part {
                            Component::Normal(name) => {
                                let name = name.to_str().ok_or(Wrong::Outside)?;
                                ahead.push_front(name.to_owned());
                            }
                            Component::ParentDir => ahead.push_front("..".to_owned()),
                            Component::CurDir => {}
                            Component::RootDir | Component::Prefix(_) => {
                                return Err(Wrong::Outside);
                            }
                        }
                    }
                }
                Kind::Folder if !is_last => {
                    let next = folder.folder(&name).map_err(failed)?;
                    let id = next.own().map_err(failed)?.id;
                    open.push((id, next));
                    names.push(name);
                }
                _ if !is_last => return Err(Wrong::NoFolder(shown(&names, &name))),
                _ => {
                    last = name;
                    about = Some(found);
                }
            }
        }
        // A path can end in a link to a folder that was passed already, or be empty: then it is that
        // folder, seen from the one above it.
        if last.is_empty() && about.is_none() {
            if let Some(name) = names.pop() {
                open.pop();
                let (_, above) = open.last().ok_or(Wrong::Outside)?;
                about = Some(above.about(&name).map_err(failed)?);
                last = name;
            } else if let Some((_, first)) = open.last() {
                about = Some(first.own().map_err(failed)?);
            }
        }
        let mut full = root.to_owned();
        full.extend(&names);
        full.extend(&missing);
        full.push(&last);
        let ids = open.iter().map(|(id, _)| id.clone()).collect();
        let (_, folder) = open.pop().ok_or(Wrong::Outside)?;
        names.extend(missing.iter().cloned());
        Ok(Self {
            folder,
            about,
            missing,
            shown: shown(&names, &last),
            name: last,
            path: full,
            ids,
        })
    }

    /// Its full path without links.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it is this folder, or something in it.
    pub fn is_in(&self, spot: &Spot) -> bool {
        let own = spot.ids.first();
        let is_it = self
            .about
            .as_ref()
            .is_some_and(|about| own == Some(&about.id));
        is_it || own.is_some_and(|own| self.ids.contains(own)) || self.path.starts_with(&spot.path)
    }

    /// Whether it is this folder, or one that has it somewhere in it.
    pub fn holds(&self, spot: &Spot) -> bool {
        let own = self
            .about
            .as_ref()
            .filter(|about| about.kind == Kind::Folder);
        own.is_some_and(|own| spot.ids.contains(&own.id)) || spot.path.starts_with(&self.path)
    }

    /// Whether it is this kind of thing.
    pub fn is(&self, kind: Kind) -> bool {
        self.about.as_ref().is_some_and(|about| about.kind == kind)
    }

    /// The path of something in it, as agents write it.
    pub fn below(&self, name: &str) -> String {
        if self.shown.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.shown.trim_end_matches('/'))
        }
    }

    /// Opens it, if it is a folder.
    pub fn open(&self) -> io::Result<Dir> {
        if self.name.is_empty() {
            // The one everything begins at. It is no link, since its path has none.
            Dir::open(&self.path)
        } else {
            self.folder.folder(&self.name)
        }
    }

    /// Makes the folders that are missing, and is in the last of them then. Answers how many it has
    /// made.
    pub fn make_folders(&mut self) -> io::Result<usize> {
        let missing = std::mem::take(&mut self.missing);
        for name in &missing {
            self.folder.make(name)?;
            // The folder above has to know of it before anything in it counts.
            self.folder.sync()?;
            self.folder = self.folder.folder(name)?;
            self.ids.push(self.folder.own()?.id);
        }
        Ok(missing.len())
    }
}

fn shown(names: &[String], last: &str) -> String {
    let mut all: Vec<_> = names.iter().map(String::as_str).collect();
    all.push(last);
    all.join("/")
}
