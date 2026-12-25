//! What agents have done and how it is taken back: `undo/<number>.json`, and beside it a folder of
//! the same number for what is kept, such as a deleted world.
//!
//! An entry is written before anything happens, and what is kept moves into its folder in one step.
//! So after a crash the folder says what is true: an entry that should keep something and has an
//! empty folder is about something that has not happened, or that was taken back.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use soulkit::files::Problem;

use crate::keys::write_private;
use crate::settings::Undoing;
use crate::share::who_gives_way;

const FOLDER: &str = "undo";
/// The highest number there was, if its entry is gone. An old number in an answer or in the log
/// never means another entry.
const LAST: &str = "last";
const DAY: u64 = 24 * 3600;
/// Bytes of [`How::data`]. All of them are in memory.
const MOST_DATA: usize = 64 * 1024;

/// How something is taken back. What the kinds are, the plugin knows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct How {
    /// The kind.
    pub kind: String,
    /// What it needs for that.
    pub data: Value,
}

/// Something that is about to happen and can be taken back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct New {
    /// What will have happened, as a sentence.
    pub about: String,
    /// How it is taken back.
    pub how: How,
    /// How many bytes move into the folder of the entry; `None` if nothing does.
    pub kept_bytes: Option<u64>,
}

/// Something an agent has done that can be taken back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Undo {
    /// Its number.
    pub number: u64,
    /// When it was, in seconds since 1970.
    pub at: u64,
    /// The id of the key.
    pub id: String,
    /// The name of the key.
    pub key: String,
    /// The full name of the function.
    pub function: String,
    /// What it was.
    #[serde(flatten)]
    pub new: New,
}

/// Whose work it is.
#[derive(Clone, Copy, Debug)]
pub struct Whose<'a> {
    /// The id of the key.
    pub id: &'a str,
    /// Its name.
    pub key: &'a str,
    /// The full name of the function.
    pub function: &'a str,
}

/// Why there is no room for something.
#[derive(Debug)]
pub enum NoRoom {
    /// It alone is larger than everything may be together.
    TooLarge,
    /// Something would go for good that nobody has named.
    Unnamed,
    /// The files.
    Failed(io::Error),
}

/// How far an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// It is written, and its work goes on.
    Begun,
    /// It can be taken back.
    Kept,
    /// It is being taken back.
    Taken,
}

#[derive(Debug, Default)]
struct Inner {
    all: BTreeMap<u64, (State, Undo)>,
    last: u64,
    problems: Vec<Problem>,
}

/// Everything that can be taken back. It touches files and belongs beside the ticks.
#[derive(Debug)]
pub struct Undos {
    folder: PathBuf,
    inner: Mutex<Inner>,
}

impl Undos {
    /// Reads what there is below the folder of the plugin.
    pub fn open(folder: &Path) -> Self {
        let folder = folder.join(FOLDER);
        let mut inner = Inner::default();
        let undos = |inner| Self {
            inner: Mutex::new(inner),
            folder: folder.clone(),
        };
        if let Ok(text) = fs::read_to_string(folder.join(LAST)) {
            inner.last = text.trim().parse().unwrap_or_default();
        }
        for file in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = file.path();
            let stem = path.file_stem().and_then(|name| name.to_str());
            let Some(number) = stem.and_then(|name| name.parse::<u64>().ok()) else {
                continue;
            };
            inner.last = inner.last.max(number);
            if path.extension().is_none_or(|end| end != "json") {
                continue;
            }
            let undo = fs::read(&path).and_then(|text| {
                let undo: Undo = serde_json::from_slice(&text)?;
                Ok(undo)
            });
            match undo {
                Ok(undo) => {
                    let has_happened = undo.new.kept_bytes.is_none()
                        || !is_empty(&folder.join(number.to_string()));
                    if has_happened {
                        inner.all.insert(number, (State::Kept, undo));
                    } else {
                        // If it cannot be deleted, the next start finds the same.
                        let _ = fs::remove_file(&path);
                        let _ = fs::remove_dir(folder.join(number.to_string()));
                    }
                }
                // What it keeps stays where it is, for people.
                Err(error) => {
                    let name = format!("{FOLDER}/{number}.json");
                    inner.problems.push(Problem::failed(name, &error));
                }
            }
        }
        undos(inner)
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The entries that could not be read, once.
    pub fn problems(&self) -> Vec<Problem> {
        std::mem::take(&mut self.inner().problems)
    }

    /// Where an entry keeps what it keeps.
    pub fn folder(&self, number: u64) -> PathBuf {
        self.folder.join(number.to_string())
    }

    /// Where all of them are, made if it is not there.
    pub fn place(&self) -> io::Result<&Path> {
        make_private(&self.folder)?;
        Ok(&self.folder)
    }

    /// Which entries go for good so that so many bytes can be kept, the oldest first.
    pub fn makes_room(&self, bytes: u64, settings: &Undoing) -> Result<Vec<Undo>, NoRoom> {
        let most = settings.size_mb.saturating_mul(1_000_000);
        if bytes > most {
            return Err(NoRoom::TooLarge);
        }
        let inner = self.inner();
        let kept = |undo: &Undo| undo.new.kept_bytes.unwrap_or_default();
        let mut size: u64 = inner.all.values().map(|(_, undo)| kept(undo)).sum();
        let mut going = Vec::new();
        for (state, undo) in inner.all.values() {
            if size.saturating_add(bytes) <= most {
                return Ok(going);
            }
            if *state == State::Kept && kept(undo) > 0 {
                size -= kept(undo);
                going.push(undo.clone());
            }
        }
        if size.saturating_add(bytes) <= most {
            Ok(going)
        } else {
            // What is being taken back at this moment needs the room.
            Err(NoRoom::TooLarge)
        }
    }

    /// Writes an entry before its work begins, and answers its number. Its folder is there and
    /// empty then. Old ones go if there are too many: those that keep nothing by their number, first
    /// of the key that has the most, the others by their size, so that many small changes never push out a world. Of those with a
    /// size only the `named` ones may go.
    pub fn begin(
        &self,
        whose: Whose<'_>,
        new: New,
        named: &[u64],
        now: u64,
        settings: &Undoing,
    ) -> Result<u64, NoRoom> {
        if new.how.data.to_string().len() > MOST_DATA {
            return Err(NoRoom::TooLarge);
        }
        let mut going = match new.kept_bytes {
            Some(bytes) => self.makes_room(bytes, settings)?,
            None => Vec::new(),
        };
        if going.iter().any(|old| !named.contains(&old.number)) {
            return Err(NoRoom::Unnamed);
        }
        self.place().map_err(NoRoom::Failed)?;
        let mut inner = self.inner();
        if new.kept_bytes.is_none() {
            let small = inner.all.values();
            let small = small
                .filter(|(state, undo)| *state == State::Kept && undo.new.kept_bytes.is_none());
            let mut small: BTreeMap<_, _> = small.map(|(_, undo)| (undo.number, undo)).collect();
            while small.len() >= settings.entries.max(1) {
                let all = small.values().map(|undo| (undo.id.as_str(), undo.number));
                let Some(oldest) = who_gives_way(all, whose.id) else {
                    break;
                };
                going.extend(small.remove(&oldest).cloned());
            }
        }
        inner.last += 1;
        let undo = Undo {
            number: inner.last,
            at: now,
            id: whose.id.to_owned(),
            key: whose.key.to_owned(),
            function: whose.function.to_owned(),
            new,
        };
        let number = undo.number;
        if undo.new.kept_bytes.is_some() {
            make_private(&self.folder(number)).map_err(NoRoom::Failed)?;
        }
        let write = || -> io::Result<()> {
            write_private(&self.file(number), &serde_json::to_vec(&undo)?)?;
            sync(&self.folder)
        };
        write().map_err(NoRoom::Failed)?;
        inner.all.insert(number, (State::Begun, undo));
        drop(inner);
        for old in going {
            // It is tried again when its time is over.
            let _ = self.remove(old.number, State::Kept);
        }
        Ok(number)
    }

    fn file(&self, number: u64) -> PathBuf {
        self.folder.join(format!("{number}.json"))
    }

    fn change(&self, number: u64, from: State, to: State) -> Option<Undo> {
        let mut inner = self.inner();
        let (state, undo) = inner.all.get_mut(&number)?;
        if *state != from {
            return None;
        }
        *state = to;
        Some(undo.clone())
    }

    /// Writes other data into an entry whose work has just happened, such as what is only known then.
    pub fn amend(&self, number: u64, data: Value) -> io::Result<()> {
        let mut inner = self.inner();
        let Some((State::Begun, undo)) = inner.all.get_mut(&number) else {
            return Ok(());
        };
        undo.new.how.data = data;
        write_private(&self.file(number), &serde_json::to_vec(undo)?)
    }

    /// Notes that the work of an entry is done: from now on it can be taken back.
    pub fn has_happened(&self, number: u64) {
        self.change(number, State::Begun, State::Kept);
    }

    /// Forgets an entry whose work has not happened. If something lies in its folder, it stays:
    /// then it has.
    pub fn has_not_happened(&self, number: u64) {
        if is_empty(&self.folder(number)) {
            // The next start finds the same.
            let _ = self.remove(number, State::Begun);
        } else {
            self.has_happened(number);
        }
    }

    /// Takes an entry to undo it. Only one gets it, until [`undone`](Self::undone) or
    /// [`not_undone`](Self::not_undone).
    pub fn take(&self, number: u64) -> Option<Undo> {
        self.change(number, State::Kept, State::Taken)
    }

    /// Forgets an entry that was taken and undone.
    pub fn undone(&self, number: u64) {
        // An entry that keeps something is known by its empty folder at the next start. Another
        // one would put back the same values once more.
        let _ = self.remove(number, State::Taken);
    }

    /// Gives an entry back that was taken and could not be undone.
    pub fn not_undone(&self, number: u64) {
        self.change(number, State::Taken, State::Kept);
    }

    /// An entry that can be taken back.
    pub fn get(&self, number: u64) -> Option<Undo> {
        let inner = self.inner();
        let (state, undo) = inner.all.get(&number)?;
        (*state == State::Kept).then(|| undo.clone())
    }

    /// What can be taken back, the newest first, all or that of the key with this id.
    pub fn list(&self, id: Option<&str>) -> Vec<Undo> {
        let inner = self.inner();
        let all = inner.all.values().rev();
        let own =
            all.filter(|(state, undo)| *state == State::Kept && id.is_none_or(|id| undo.id == id));
        own.map(|(_, undo)| undo.clone()).collect()
    }

    /// Until when an entry stays, in seconds since 1970, if nothing needs its room before.
    pub fn ends(undo: &Undo, settings: &Undoing) -> u64 {
        undo.at + u64::from(settings.days) * DAY
    }

    /// Whether the time of an entry is over.
    pub fn is_due(&self, now: u64, settings: &Undoing) -> bool {
        let inner = self.inner();
        let oldest = inner.all.values().find(|(state, _)| *state == State::Kept);
        oldest.is_some_and(|(_, undo)| Self::ends(undo, settings) <= now)
    }

    /// Deletes for good what is too old, and what an earlier end has left half deleted.
    pub fn tidy(&self, now: u64, settings: &Undoing) {
        let old = self.list(None).into_iter();
        for undo in old.filter(|undo| Self::ends(undo, settings) <= now) {
            // It is tried again the next time.
            let _ = self.remove(undo.number, State::Kept);
        }
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            if file.path().extension().is_some_and(|end| end == "gone") {
                let _ = fs::remove_dir_all(file.path());
            }
        }
    }

    /// Deletes an entry with what it keeps. It is gone from the list in one step; the files follow.
    fn remove(&self, number: u64, from: State) -> io::Result<()> {
        let mut inner = self.inner();
        if inner
            .all
            .get(&number)
            .is_none_or(|(state, _)| *state != from)
        {
            return Ok(());
        }
        let gone = self.folder.join(format!("{number}.gone"));
        match fs::rename(self.folder(number), &gone) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if number == inner.last {
            write_private(&self.folder.join(LAST), number.to_string().as_bytes())?;
        }
        fs::remove_file(self.file(number))?;
        inner.all.remove(&number);
        // Large ones take a while, and nobody has to wait for that.
        drop(inner);
        match fs::remove_dir_all(gone) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// Whether there is nothing in a folder, or no such folder.
fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut files| files.next().is_none()) || !folder.exists()
}

/// Makes a folder only the user of the server can look into.
pub fn make_private(folder: &Path) -> io::Result<()> {
    let mut maker = DirBuilder::new();
    maker.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(folder)
}

/// Brings the names in a folder to the disk, so that a new or moved file is there after a loss of
/// power, too.
pub fn sync(folder: &Path) -> io::Result<()> {
    if cfg!(unix) {
        fs::File::open(folder)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use soulkit::testing::folder;

    use super::*;

    const WHOSE: Whose<'_> = Whose {
        id: "k1",
        key: "helper",
        function: "worlds.set",
    };

    fn new(kept_bytes: Option<u64>) -> New {
        New {
            about: "Something is done.".to_owned(),
            how: How {
                kind: "call".to_owned(),
                data: json!({ "a": 1 }),
            },
            kept_bytes,
        }
    }

    fn settings(entries: usize) -> Undoing {
        Undoing {
            days: 2,
            size_mb: 1,
            entries,
        }
    }

    /// Begins and ends an entry, with a file in its folder if it keeps something.
    fn done(undos: &Undos, kept_bytes: Option<u64>, at: u64) -> u64 {
        let number = undos
            .begin(WHOSE, new(kept_bytes), &[1], at, &settings(3))
            .unwrap();
        if kept_bytes.is_some() {
            fs::write(undos.folder(number).join("a"), "kept").unwrap();
        }
        undos.has_happened(number);
        number
    }

    fn numbers(undos: &Undos) -> Vec<u64> {
        undos.list(None).iter().map(|undo| undo.number).collect()
    }

    #[test]
    fn entries_come_back_after_a_restart() {
        let folder = folder("undo-restart");
        let undos = Undos::open(&folder);
        assert_eq!((done(&undos, None, 5), done(&undos, Some(9), 6)), (1, 2));
        let undos = Undos::open(&folder);
        assert_eq!(undos.list(Some("k1")), undos.list(None));
        assert_eq!(undos.list(Some("k2")), []);
        assert_eq!(undos.get(2).unwrap().new, new(Some(9)));
        assert!(undos.folder(2).join("a").exists());
        assert_eq!(undos.take(2).unwrap().number, 2);
        assert_eq!((undos.take(2), undos.get(2)), (None, None));
        undos.not_undone(2);
        undos.take(2).unwrap();
        undos.undone(2);
        assert_eq!(numbers(&undos), [1]);
        // The number of an entry that is gone is not given again.
        let undos = Undos::open(&folder);
        assert_eq!((numbers(&undos), done(&undos, None, 7)), (vec![1], 3));
    }

    #[test]
    fn the_folder_says_what_has_happened_before_a_crash() {
        let folder = folder("undo-crash");
        let undos = Undos::open(&folder);
        // Neither the first nor the second was ended; only the second has moved something.
        undos
            .begin(WHOSE, new(Some(9)), &[], 5, &settings(9))
            .unwrap();
        undos
            .begin(WHOSE, new(Some(9)), &[], 5, &settings(9))
            .unwrap();
        fs::write(undos.folder(2).join("a"), "kept").unwrap();
        assert_eq!(numbers(&undos), [] as [u64; 0]);
        assert_eq!(numbers(&Undos::open(&folder)), [2]);
        // The same without a crash, for a call that has failed.
        undos.has_not_happened(1);
        undos.has_not_happened(2);
        assert_eq!(numbers(&undos), [2]);
        fs::write(folder.join("undo/2.json"), "{ damaged").unwrap();
        let undos = Undos::open(&folder);
        assert_eq!((undos.problems().len(), numbers(&undos)), (1, vec![]));
        undos.tidy(u64::MAX, &settings(9));
        assert!(undos.folder(2).join("a").exists());
    }

    #[test]
    fn small_ones_never_push_out_what_is_kept() {
        let undos = Undos::open(&folder("undo-bounds"));
        done(&undos, Some(600_000), 5);
        for _ in 0..4 {
            done(&undos, None, 5);
        }
        assert_eq!(numbers(&undos), [5, 4, 3, 1]);
        let going = undos.makes_room(500_000, &settings(3)).unwrap();
        assert_eq!(
            going.iter().map(|undo| undo.number).collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(undos.makes_room(400_000, &settings(3)).unwrap().len(), 0);
        assert!(matches!(
            undos.makes_room(1_000_001, &settings(3)),
            Err(NoRoom::TooLarge)
        ));
        let other = Whose { id: "k2", ..WHOSE };
        // Those of the key that has more go first.
        let number = undos.begin(other, new(None), &[], 5, &settings(3)).unwrap();
        undos.has_happened(number);
        done(&undos, None, 5);
        done(&undos, None, 5);
        assert_eq!(undos.list(Some("k2")).len(), 1);
        let unnamed = undos.begin(WHOSE, new(Some(500_000)), &[2], 5, &settings(3));
        assert!(matches!(unnamed, Err(NoRoom::Unnamed)) && undos.folder(1).exists());
        done(&undos, Some(500_000), 5);
        assert_eq!(numbers(&undos), [9, 8, 7, 6]);
        assert!(!undos.folder(1).exists());
    }

    #[test]
    fn old_ones_go() {
        let undos = Undos::open(&folder("undo-old"));
        done(&undos, Some(1), 0);
        done(&undos, None, DAY);
        assert!(!undos.is_due(2 * DAY - 1, &settings(3)));
        assert!(undos.is_due(2 * DAY, &settings(3)));
        undos.tidy(2 * DAY, &settings(3));
        assert_eq!(numbers(&undos), [2]);
        assert!(!undos.folder(1).exists() && !undos.folder.join("1.gone").exists());
    }
}
