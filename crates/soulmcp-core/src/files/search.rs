//! Finds a text in the files of a folder, as a key reads them: what is hidden is not found, or
//! somebody could guess it letter by letter.

use std::time::Instant;

use super::dir::{Dir, Kind};
use super::mask::Mask;
use super::place::{Place, Wrong};
use super::read::Lines;
use super::rules::Rules;

/// Files that are looked into for one answer.
const MOST_FILES: u32 = 20_000;
/// Bytes of a file. What people write is smaller.
const MOST_BYTES: u64 = 16 << 20;
/// Bytes of all of them together.
const MOST_ALL: u64 = 256 << 20;
/// Names in one folder.
const MOST_NAMES: usize = 50_000;
/// Folders in each other.
const DEEPEST: usize = 32;
/// Letters of a line that are told.
const MOST_LETTERS: usize = 200;
/// Ends of names of files that are no text. Others are noticed by what is in them.
const NO_TEXT: [&str; 18] = [
    "mca", "mcc", "vwr", "dat", "dat_old", "nbt", "jar", "soul", "wasm", "so", "gz", "zip", "png",
    "ogg", "db", "sqlite", "schem", "lock",
];

/// What is looked for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The text, whatever the case of the letters.
    pub text: &'a str,
    /// Only files with this in their name, such as `.yml`.
    pub name: Option<&'a str>,
    /// How many lines are told.
    pub limit: usize,
    /// Until when.
    pub end: Instant,
    /// Whether addresses are shown.
    pub sees_private: bool,
}

/// A line with the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The file.
    pub path: String,
    /// The number of the line, from 1.
    pub line: u64,
    /// The line, or what stands around the text.
    pub text: String,
}

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The lines, by the names of the files.
    pub hits: Vec<Hit>,
    /// How many files were looked into.
    pub files: u32,
    /// Why there may be more.
    pub stopped: Option<&'static str>,
    bytes: u64,
}

/// Looks through a folder and those in it, or through one file.
pub fn search(rules: &Rules, place: &Place, wanted: &Wanted<'_>) -> Result<Found, Wrong> {
    let mut found = Found::default();
    let failed = |error| Wrong::Failed(place.shown.clone(), error);
    if place.is(Kind::Folder) {
        let folder = place.open().map_err(failed)?;
        inside(rules, &folder, &place.shown, wanted, DEEPEST, &mut found);
    } else {
        rules.may_read(place)?;
        file(
            &place.folder,
            &place.name,
            &place.shown,
            wanted,
            rules,
            &mut found,
        );
    }
    Ok(found)
}

fn inside(
    rules: &Rules,
    folder: &Dir,
    path: &str,
    wanted: &Wanted<'_>,
    deep: usize,
    found: &mut Found,
) {
    let Ok(mut names) = folder.names(MOST_NAMES) else {
        return;
    };
    names.sort_unstable();
    let below = |name: &str| {
        if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}/{name}")
        }
    };
    let mut folders = Vec::new();
    for name in names {
        if found.stopped.is_some() {
            return;
        }
        match folder.about(&name).map(|about| (about.kind, about.size)) {
            Ok((Kind::Folder, _)) => folders.push(name),
            Ok((Kind::File, size)) => {
                let is_meant = wanted
                    .name
                    .is_none_or(|part| name.to_lowercase().contains(&part.to_lowercase()));
                let end = name
                    .rsplit('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !is_meant || size > MOST_BYTES || NO_TEXT.contains(&end.as_str()) {
                    continue;
                }
                let path = below(&name);
                // By its path, since each file has rules of its own.
                if rules
                    .find(&path, false)
                    .and_then(|place| rules.may_read(&place))
                    .is_ok()
                {
                    file(folder, &name, &path, wanted, rules, found);
                }
            }
            // A link leads to something that has a place of its own.
            _ => {}
        }
    }
    if deep == 0 {
        found.stopped = Some("the folders are too deep");
        return;
    }
    for name in folders {
        let path = below(&name);
        if found.stopped.is_none()
            && rules.find(&path, false).is_ok()
            && let Ok(folder) = folder.folder(&name)
        {
            inside(rules, &folder, &path, wanted, deep - 1, found);
        }
    }
}

fn file(
    folder: &Dir,
    name: &str,
    path: &str,
    wanted: &Wanted<'_>,
    rules: &Rules,
    found: &mut Found,
) {
    if found.files >= MOST_FILES || found.bytes >= MOST_ALL {
        found.stopped = Some("there are very many files");
        return;
    }
    if Instant::now() >= wanted.end {
        found.stopped = Some("it took too long");
        return;
    }
    let Ok((from, about)) = folder.file(name) else {
        return;
    };
    found.files += 1;
    found.bytes += about.size;
    let mut mask = Mask::new(name, rules.sees_secrets, wanted.sees_private);
    let mut lines = Lines::new(from);
    let text = wanted.text.to_lowercase();
    let mut number = 0;
    while let Ok(Some(line)) = lines.next_line() {
        number += 1;
        let shown = mask.line(&line);
        let small = shown.to_lowercase();
        let Some(at) = small.find(&text) else {
            continue;
        };
        if found.hits.len() >= wanted.limit {
            found.stopped = Some("there are more lines with this text");
            return;
        }
        // Small letters can be longer than large ones; then it begins a little beside.
        let start = shown.floor_char_boundary(at.saturating_sub(MOST_LETTERS / 4).min(shown.len()));
        let start = if shown.len() <= MOST_LETTERS {
            0
        } else {
            start
        };
        let own = shown.get(start..).unwrap_or_default();
        let end = own.floor_char_boundary(MOST_LETTERS.min(own.len()));
        let mut text = own.get(..end).unwrap_or_default().trim().to_owned();
        if start > 0 {
            text.insert(0, '…');
        }
        if end < own.len() {
            text.push('…');
        }
        let path = path.to_owned();
        found.hits.push(Hit {
            path,
            line: number,
            text,
        });
    }
}
