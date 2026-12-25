//! A folder that is held open. What is in it is opened from there by a single name and never
//! through a link, so nobody can put another folder in between after a path was checked.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// What something in a folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A file.
    File,
    /// A folder.
    Folder,
    /// A link to something else.
    Link,
    /// A device, a pipe or the like.
    Other,
}

/// What is known of something in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// What it is.
    pub kind: Kind,
    /// Its bytes.
    pub size: u64,
    /// When it was changed, in nanoseconds since 1970.
    pub modified: u128,
    /// Which one it is on this machine.
    pub id: Id,
}

impl About {
    /// When it was changed, in seconds since 1970.
    pub fn seconds(&self) -> u64 {
        u64::try_from(self.modified / 1_000_000_000).unwrap_or_default()
    }
}

pub use system::{Dir, Id};

/// A name with its letters the other way round, large and small. `None` if that is the same name.
fn turned(name: &str) -> Option<String> {
    let turn = |c: char| {
        if c.is_ascii_lowercase() {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        }
    };
    let turned: String = name.chars().map(turn).collect();
    (turned != name).then_some(turned)
}

/// How something is really called that was found by `name`, where large and small letters are the
/// same: rules go by names, and `LOGS` is `logs` there. `None` if it is called that way, or if
/// the letters count. `about` finds something by its name, `names` are all there are.
fn spelled(
    name: &str,
    about: impl Fn(&str) -> io::Result<About>,
    names: impl FnOnce() -> io::Result<Vec<String>>,
) -> io::Result<Option<String>> {
    let id = |name: &str| about(name).ok().map(|about| about.id);
    let own = id(name);
    if own.is_none() || turned(name).is_none_or(|turned| id(&turned) != own) {
        return Ok(None);
    }
    let names = names()?;
    if names.iter().any(|other| other == name) {
        return Ok(None);
    }
    let small = name.to_lowercase();
    let mut alike = names.iter().filter(|other| other.to_lowercase() == small);
    let real = alike
        .next()
        .or_else(|| names.iter().find(|other| id(other) == own));
    // It is gone by now, or nobody can tell what it is.
    real.cloned()
        .map(Some)
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Names in one folder that are looked at for the real one.
const MOST_NAMES: usize = 1_000_000;

impl Dir {
    /// How something in it is really called that was found by this name, if it is another one.
    pub fn real_name(&self, name: &str) -> io::Result<Option<String>> {
        spelled(name, |name| self.about(name), || self.names(MOST_NAMES))
    }
}

#[cfg(unix)]
mod system {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;

    use rustix::fd::OwnedFd;
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};

    use super::{About, File, Kind, Path, PathBuf, io};

    /// The disk and the number on it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Id(u64, u64);

    impl Id {
        /// Whether both are on the same disk.
        pub const fn shares_disk(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }

    /// A folder that is held open.
    #[derive(Debug)]
    pub struct Dir(OwnedFd);

    #[allow(
        clippy::unnecessary_cast,
        clippy::cast_lossless,
        clippy::cast_sign_loss,
        clippy::useless_conversion,
        reason = "the types differ from system to system"
    )]
    fn about(stat: &fs::Stat) -> About {
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::RegularFile => Kind::File,
            FileType::Directory => Kind::Folder,
            FileType::Symlink => Kind::Link,
            _ => Kind::Other,
        };
        About {
            kind,
            size: stat.st_size as u64,
            modified: stat.st_mtime.max(0) as u128 * 1_000_000_000 + stat.st_mtime_nsec as u128,
            id: Id(stat.st_dev as u64, stat.st_ino as u64),
        }
    }

    impl Dir {
        const FOLDER: OFlags = OFlags::RDONLY
            .union(OFlags::DIRECTORY)
            .union(OFlags::CLOEXEC);

        /// Opens a folder of ours by its path.
        pub fn open(path: &Path) -> io::Result<Self> {
            Ok(Self(fs::open(path, Self::FOLDER, Mode::empty())?))
        }

        /// Opens a folder in this one.
        pub fn folder(&self, name: &str) -> io::Result<Self> {
            let how = Self::FOLDER | OFlags::NOFOLLOW;
            Ok(Self(fs::openat(&self.0, name, how, Mode::empty())?))
        }

        /// Where a link in it leads.
        pub fn link(&self, name: &str) -> io::Result<PathBuf> {
            let target = fs::readlinkat(&self.0, name, Vec::new())?;
            Ok(OsStr::from_bytes(target.as_bytes()).into())
        }

        /// What something in it is.
        pub fn about(&self, name: &str) -> io::Result<About> {
            Ok(about(&fs::statat(
                &self.0,
                name,
                AtFlags::SYMLINK_NOFOLLOW,
            )?))
        }

        /// What this folder is.
        pub fn own(&self) -> io::Result<About> {
            Ok(about(&fs::fstat(&self.0)?))
        }

        /// Opens a file in it for reading.
        pub fn file(&self, name: &str) -> io::Result<(File, About)> {
            // Opening a pipe would wait for its other end.
            let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            let file = fs::openat(&self.0, name, how, Mode::empty())?;
            let about = about(&fs::fstat(&file)?);
            if about.kind != Kind::File {
                return Err(io::Error::other("it is no file"));
            }
            Ok((file.into(), about))
        }

        /// Makes a file in it that is not there yet, with the rights of `like`, another one in it.
        pub fn create(&self, name: &str, like: Option<&str>) -> io::Result<File> {
            let how =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let like = like.and_then(|like| {
                let stat = fs::statat(&self.0, like, AtFlags::SYMLINK_NOFOLLOW).ok()?;
                Some(Mode::from_raw_mode(stat.st_mode) & Mode::from_raw_mode(0o777))
            });
            let mode = like.unwrap_or(Mode::from_raw_mode(0o644));
            let file = fs::openat(&self.0, name, how, mode)?;
            if like.is_some() {
                // The mask of the process would take some of them away.
                fs::fchmod(&file, mode)?;
            }
            Ok(file.into())
        }

        /// Makes a folder in it.
        pub fn make(&self, name: &str) -> io::Result<()> {
            Ok(fs::mkdirat(&self.0, name, Mode::from_raw_mode(0o755))?)
        }

        /// Moves something from here into another folder in one step, over what is there only if it
        /// `replaces`.
        pub fn rename(&self, from: &str, to: &Self, name: &str, replaces: bool) -> io::Result<()> {
            if replaces {
                return Ok(fs::renameat(&self.0, from, &to.0, name)?);
            }
            #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
            {
                use rustix::io::Errno;
                let how = fs::RenameFlags::NOREPLACE;
                match fs::renameat_with(&self.0, from, &to.0, name, how) {
                    // Not every file system can do that.
                    Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {}
                    moved => return Ok(moved?),
                }
            }
            if to.about(name).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            Ok(fs::renameat(&self.0, from, &to.0, name)?)
        }

        /// Deletes a file in it.
        pub fn remove(&self, name: &str) -> io::Result<()> {
            Ok(fs::unlinkat(&self.0, name, AtFlags::empty())?)
        }

        /// Deletes an empty folder in it.
        pub fn remove_folder(&self, name: &str) -> io::Result<()> {
            Ok(fs::unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
        }

        /// The names in it, at most so many, without those that are no text.
        pub fn names(&self, most: usize) -> io::Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in fs::Dir::read_from(&self.0)? {
                let entry = entry?;
                if let Ok(name) = entry.file_name().to_str()
                    && ![".", ".."].contains(&name)
                {
                    names.push(name.to_owned());
                    if names.len() >= most {
                        break;
                    }
                }
            }
            Ok(names)
        }

        /// Brings the names in it to the disk.
        pub fn sync(&self) -> io::Result<()> {
            Ok(fs::fsync(&self.0)?)
        }
    }
}

#[cfg(not(unix))]
mod system {
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::time::UNIX_EPOCH;

    use super::{About, File, Kind, Path, PathBuf, io};

    /// `FILE_SHARE_READ | FILE_SHARE_WRITE`: while it is open nobody renames or deletes it.
    const STAYS: u32 = 1 | 2;
    /// `FILE_FLAG_BACKUP_SEMANTICS`, which folders need, and `FILE_FLAG_OPEN_REPARSE_POINT`, which
    /// opens a link itself.
    const ITSELF: u32 = 0x0200_0000 | 0x0020_0000;

    /// The full path, as the system writes it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Id(PathBuf);

    impl Id {
        /// Whether both are on the same disk.
        pub fn shares_disk(&self, other: &Self) -> bool {
            self.0.components().next() == other.0.components().next()
        }
    }

    /// A folder that is held open, so that it stays where it is.
    #[derive(Debug)]
    pub struct Dir {
        path: PathBuf,
        _held: File,
    }

    fn about(path: &Path) -> io::Result<About> {
        let about = fs::symlink_metadata(path)?;
        let kind = about.file_type();
        let kind = if kind.is_symlink() {
            Kind::Link
        } else if kind.is_dir() {
            Kind::Folder
        } else if kind.is_file() {
            Kind::File
        } else {
            Kind::Other
        };
        let modified = about.modified()?.duration_since(UNIX_EPOCH);
        let id = if kind == Kind::Link {
            path.to_owned()
        } else {
            fs::canonicalize(path)?
        };
        Ok(About {
            kind,
            size: about.len(),
            modified: modified.map_or(0, |since| since.as_nanos()),
            id: Id(id),
        })
    }

    impl Dir {
        fn held(path: PathBuf) -> io::Result<Self> {
            let mut options = OpenOptions::new();
            let options = options.read(true).share_mode(STAYS).custom_flags(ITSELF);
            let held = options.open(&path)?;
            // Looked at after it is held: from here on it cannot become a link.
            if about(&path)?.kind != Kind::Folder {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            Ok(Self { path, _held: held })
        }

        /// Opens a folder of ours by its path.
        pub fn open(path: &Path) -> io::Result<Self> {
            Self::held(fs::canonicalize(path)?)
        }

        /// Opens a folder in this one.
        pub fn folder(&self, name: &str) -> io::Result<Self> {
            Self::held(self.path.join(name))
        }

        /// Where a link in it leads.
        pub fn link(&self, name: &str) -> io::Result<PathBuf> {
            fs::read_link(self.path.join(name))
        }

        /// What something in it is.
        pub fn about(&self, name: &str) -> io::Result<About> {
            about(&self.path.join(name))
        }

        /// What this folder is.
        pub fn own(&self) -> io::Result<About> {
            about(&self.path)
        }

        /// Opens a file in it for reading.
        pub fn file(&self, name: &str) -> io::Result<(File, About)> {
            let path = self.path.join(name);
            let mut options = OpenOptions::new();
            let file = options.read(true).custom_flags(ITSELF).open(&path)?;
            let about = about(&path)?;
            if about.kind != Kind::File || !file.metadata()?.is_file() {
                return Err(io::Error::other("it is no file"));
            }
            Ok((file, about))
        }

        /// Makes a file in it that is not there yet. It gets its rights from the folder.
        pub fn create(&self, name: &str, _: Option<&str>) -> io::Result<File> {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            options.open(self.path.join(name))
        }

        /// Makes a folder in it.
        pub fn make(&self, name: &str) -> io::Result<()> {
            fs::create_dir(self.path.join(name))
        }

        /// Moves something from here into another folder in one step, over what is there only if it
        /// `replaces`.
        pub fn rename(&self, from: &str, to: &Self, name: &str, replaces: bool) -> io::Result<()> {
            let to = to.path.join(name);
            if !replaces && fs::symlink_metadata(&to).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(self.path.join(from), to)
        }

        /// Deletes a file in it.
        pub fn remove(&self, name: &str) -> io::Result<()> {
            fs::remove_file(self.path.join(name))
        }

        /// Deletes an empty folder in it.
        pub fn remove_folder(&self, name: &str) -> io::Result<()> {
            fs::remove_dir(self.path.join(name))
        }

        /// The names in it, at most so many, without those that are no text.
        pub fn names(&self, most: usize) -> io::Result<Vec<String>> {
            let mut names = Vec::new();
            for entry in fs::read_dir(&self.path)? {
                names.extend(entry?.file_name().into_string().ok());
                if names.len() >= most {
                    break;
                }
            }
            Ok(names)
        }

        /// Brings the names in it to the disk, which the system does by itself here.
        #[allow(clippy::unnecessary_wraps, reason = "others can fail")]
        pub fn sync(&self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder;

    use super::*;

    #[test]
    fn a_name_is_what_the_folder_calls_it() {
        let path = folder("dir-names").canonicalize().unwrap();
        for name in ["logs", "a", "b"] {
            std::fs::write(path.join(name), name).unwrap();
        }
        let dir = Dir::open(&path).unwrap();
        let names = || dir.names(9);
        // As on a disk where large and small letters are the same.
        let about = |name: &str| dir.about(&name.to_lowercase());
        let real = |name: &str| spelled(name, about, names).unwrap();
        assert_eq!(real("LOGS").as_deref(), Some("logs"));
        assert_eq!(real("Logs").as_deref(), Some("logs"));
        assert_eq!((real("logs"), real("none"), real("..")), (None, None, None));
        // Here they may be different.
        assert_eq!(dir.real_name("logs").unwrap(), None);
    }
}
