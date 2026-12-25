//! The backups of the server on the disk: which one goes for a new one, and which key has made each.
//!
//! Soulshale names them `world-2026-12-25_10-00-00.manifest` or `.zip`, with a name behind the time
//! if a person has given one. It keeps so many of those without a name and deletes the oldest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::keys::write_private;

const FILE: &str = "backups.json";

/// Where the server puts them: `folder` is `backup.directory` as its settings have it, with the
/// quotation marks.
pub fn folder(server: &Path, folder: &str) -> PathBuf {
    let value: Option<toml::Value> = folder.parse().ok();
    let own = value.as_ref().and_then(toml::Value::as_str);
    server.join(own.unwrap_or("backups"))
}

/// The files of the backups without a name of this world, the oldest first.
pub fn unnamed(folder: &Path, world: &str) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let name = entry?.file_name().into_string().unwrap_or_default();
        if stamp(&name, world).is_some() {
            files.push(name);
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// The time in the name of a backup without a name of its own.
fn stamp<'a>(file: &'a str, world: &str) -> Option<&'a str> {
    let own = file.strip_prefix(world)?.strip_prefix('-')?;
    let ends = [".manifest", ".zip"];
    let stamp = ends.iter().find_map(|end| own.strip_suffix(end))?;
    let form = "0000-00-00_00-00-00";
    let fits = |(c, form): (char, char)| match form {
        '0' => c.is_ascii_digit(),
        sign => c == sign,
    };
    let is_stamp = stamp.len() == form.len() && stamp.chars().zip(form.chars()).all(fits);
    is_stamp.then_some(stamp)
}

/// Those that go when one more is made and the server keeps so many; 0 keeps all.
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
    fn only_those_without_a_name_go() {
        let server = empty("backups");
        let backups = folder(&server, "\"kept/here\"");
        assert_eq!(backups, server.join("kept/here"));
        assert_eq!(unnamed(&backups, "world").unwrap(), [""; 0]);
        fs::create_dir_all(backups.join("objects")).unwrap();
        for file in [
            "world-2026-12-25_10-00-00.manifest",
            "world-2026-12-05_10-00-00.zip",
            "world-2026-12-04_10-00-00-before-update.manifest",
            "other-2026-12-03_10-00-00.manifest",
            "world-notes.zip",
        ] {
            fs::write(backups.join(file), "").unwrap();
        }
        let files = unnamed(&backups, "world").unwrap();
        let [old, new] = files.as_slice() else {
            panic!("{files:?}");
        };
        assert_eq!(old, "world-2026-12-05_10-00-00.zip");
        assert_eq!(new, "world-2026-12-25_10-00-00.manifest");
        for (kept, gone) in [(0, 0), (1, 2), (2, 1), (3, 0)] {
            assert_eq!(going(&files, kept).len(), gone, "{kept}");
        }
        assert_eq!(going(&files, 2), [old.as_str()]);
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
