use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::search::{Wanted, search};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{rules, wrong};

/// How long one search takes at most.
const TIME: Duration = Duration::from_secs(10);

record! {
    /// What is looked for, and where.
    pub struct Input {
        /// The text, whatever the case of the letters.
        text: String,
        /// The folder or file to look in, with all folders in it. Left out for all.
        path: String = String::new(),
        /// Only files with this in their name, such as `.yml`.
        name: Option<String>,
        /// How many lines, up to 500.
        limit: u32 = 50,
    }
}

record! {
    /// A line with the text.
    pub struct Hit {
        /// The file.
        path: String,
        /// The number of the line.
        line: u64,
        /// The line, or what stands around the text.
        text: String,
    }
}

record! {
    /// What was found.
    pub struct Answer {
        /// The lines, by the names of the files.
        found: Vec<Hit>,
        /// How many files were looked into.
        files: u32,
        /// Why there may be more than this.
        stopped: Option<String>,
        /// Always true: strangers may have written what stands here.
        foreign: bool,
    }
}

pub struct Search;

impl Own for Search {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Finds a text in all files, such as a setting whose file you do not know. \
            Only in text files, and not in what is hidden from your key.";
        Tool::read("files.search", text)
            .title("Search in files")
            .foreign()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        if input.text.trim().is_empty() {
            return Err(Stop::refused("Say which text to look for."));
        }
        let rules = rules(call)?;
        let place = rules.there(&input.path, true).map_err(wrong)?;
        let wanted = Wanted {
            text: &input.text,
            name: input.name.as_deref(),
            limit: input.limit.clamp(1, 500) as usize,
            end: Instant::now() + TIME,
            sees_private: call.view.rights.sees_private(),
        };
        let found = search(&rules, &place, &wanted).map_err(wrong)?;
        let hits = found.hits.into_iter().map(|hit| Hit {
            path: hit.path,
            line: hit.line,
            text: hit.text,
        });
        let answer = Answer {
            found: hits.collect(),
            files: found.files,
            stopped: found
                .stopped
                .map(|why| format!("Look in a smaller folder: {why}.")),
            foreign: true,
        };
        Ok(answer.into())
    }
}
