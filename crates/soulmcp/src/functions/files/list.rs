use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulmcp_core::files::Kind;
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{changed, rules, wrong};

/// Names in one folder that are looked at.
const MOST: usize = 100_000;

record! {
    /// Which folder.
    pub struct Input {
        /// The folder, by its path: `plugins/Shop`. Left out for the main folder.
        path: String = String::new(),
        /// Only names with this in them, such as `.yml`.
        name: Option<String>,
        /// How many, up to 1000.
        limit: u32 = 200,
        /// Only those behind this name: `next` of the answer before.
        after: Option<String>,
    }
}

words! {
    /// What something is.
    pub enum What {
        /// A file.
        File = "file",
        /// A folder.
        Folder = "folder",
        /// A link to something else.
        Link = "link",
        /// A device or the like.
        Odd = "odd",
    }
}

record! {
    /// Something in a folder.
    pub struct Entry {
        /// Its name.
        name: String,
        /// What it is.
        what: What = What::File,
        /// The bytes of a file.
        bytes: Option<u64>,
        /// When it was changed. Of a file of a player only the day, unless your key sees private data.
        changed: String,
    }
}

record! {
    /// What is in a folder.
    pub struct Answer {
        /// The folder.
        path: String,
        /// What is in it, by name.
        entries: Vec<Entry>,
        /// How many there are in all.
        all: u32,
        /// If there are more: what to give as `after` for them.
        next: Option<String>,
    }
}

pub struct List;

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What is in a folder: files and folders with size and time. For the \
            state of plugins ask plugins.list.";
        Tool::read("files.list", text).title("List a folder")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let rules = rules(call)?;
        let place = rules.there(&input.path, true).map_err(wrong)?;
        if !place.is(Kind::Folder) {
            let why = format!("{} is no folder. files.read reads a file.", place.shown);
            return Err(Stop::Refused(why));
        }
        let failed = |error| Stop::Failed(format!("{}: {error}.", place.shown));
        let folder = place.open().map_err(failed)?;
        let mut names = folder.names(MOST).map_err(failed)?;
        let part = input.name.map(|name| name.to_lowercase());
        names.retain(|name| {
            let is_meant = part
                .as_ref()
                .is_none_or(|part| name.to_lowercase().contains(part));
            is_meant && rules.shows(&place, name)
        });
        names.sort_unstable();
        let all = u32::try_from(names.len()).unwrap_or(u32::MAX);
        if let Some(after) = &input.after {
            names.retain(|name| name > after);
        }
        let limit = input.limit.clamp(1, 1000) as usize;
        let next = names.get(limit).and_then(|_| names.get(limit - 1)).cloned();
        names.truncate(limit);
        let entry = |name: String| {
            // It can be gone by now.
            let about = folder.about(&name).ok()?;
            let is_file = about.kind == Kind::File;
            Some(Entry {
                changed: changed(call, &name, &about),
                // Nobody sees such letters, and a name with them would lead nowhere without them.
                name: if name.contains(hide::is_invisible) {
                    name.escape_debug().to_string()
                } else {
                    name
                },
                what: match about.kind {
                    Kind::File => What::File,
                    Kind::Folder => What::Folder,
                    Kind::Link => What::Link,
                    Kind::Other => What::Odd,
                },
                bytes: is_file.then_some(about.size),
            })
        };
        let answer = Answer {
            entries: names.into_iter().filter_map(entry).collect(),
            path: place.shown.clone(),
            all,
            next,
        };
        Ok(answer.into())
    }
}
