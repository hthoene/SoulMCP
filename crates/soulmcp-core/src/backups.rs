//! The backups of the server: which one goes for a new one, and which key has made each. Soulshale
//! keeps so many of those without a name of their own and deletes the oldest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::keys::write_private;

const FILE: &str = "backups.json";

/// Those that go when one more is made and the server keeps so many; 0 keeps all. `files` are those
/// without a name, the oldest first.
pub fn going(files: &[String], kept: usize) -> &[String] {
    let more = (files.len() + 1).saturating_sub(kept);
    let more = if kept == 0 { 0 } else { more.min(files.len()) };
    files.get(..more).unwrap_or_default()
}

/// Which key has made which backup, in a file of the plugin.
#[derive(Debug)]
pub struct Makers {
    file: PathBuf,
    /// The id of the key for each file.
    all: BTreeMap<String, String>,
}

impl Makers {
    /// Reads what is known. Of what cannot be read nobody knows who has made it, so a person is
    /// asked.
    pub fn open(folder: &Path) -> Self {
        let file = folder.join(FILE);
        let text = fs::read(&file).unwrap_or_default();
        let all = serde_json::from_slice(&text).unwrap_or_default();
        Self { file, all }
    }

    /// Whether the key with this id has made it.
    pub fn is_by(&self, file: &str, id: &str) -> bool {
        self.all.get(file).is_some_and(|maker| maker == id)
    }

    /// Notes who has made one, and forgets those that are gone: `there` are all there are.
    pub fn note(&mut self, file: &str, id: &str, there: &[String]) -> io::Result<()> {
        self.all.retain(|file, _| there.contains(file));
        self.all.insert(file.to_owned(), id.to_owned());
        let text = serde_json::to_vec(&self.all).map_err(io::Error::other)?;
        write_private(&self.file, &text)
    }
}

#[cfg(test)]
mod tests {
    use soulkit::testing::folder as empty;

    use super::*;

    #[test]
    fn the_oldest_go() {
        let files = ["old", "new"].map(str::to_owned);
        for (kept, gone) in [(0, 0), (1, 2), (2, 1), (3, 0)] {
            assert_eq!(going(&files, kept).len(), gone, "{kept}");
        }
        assert_eq!(going(&files, 2), ["old"]);
        assert_eq!(going(&[], 1), [""; 0]);
    }

    #[test]
    fn it_is_known_who_has_made_one() {
        let own = empty("makers");
        let there = ["a".to_owned(), "b".to_owned()];
        Makers::open(&own).note("gone", "k1", &there).unwrap();
        Makers::open(&own).note("a", "k1", &there).unwrap();
        Makers::open(&own).note("b", "k2", &there).unwrap();
        let makers = Makers::open(&own);
        assert!(makers.is_by("a", "k1") && makers.is_by("b", "k2"));
        assert!(!makers.is_by("b", "k1") && !makers.is_by("gone", "k1"));
    }
}
