use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::edit::{self, Change};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::{Own, Reply};
use super::mask;
use super::text::{Text, Writing, Written, no_edit};

record! {
    /// What to write. Either `text`, or `old` and `new`.
    pub struct Input {
        /// The file by its path, which begins in the main folder: `plugins/Shop/config.yml`. Folders that are
        /// missing are made.
        path: String,
        /// The whole new content. For a file that is there already also give its `version`.
        text: Option<String>,
        /// The passage to change, exactly as files.read shows it, without the numbers of the lines. It
        /// has to be there once.
        old: Option<String>,
        /// What comes instead of it.
        new: Option<String>,
        /// The `version` files.read has answered. Nothing is written if the file has changed since.
        version: Option<String>,
    }
}

pub struct Write;

fn plan(call: &Call<'_>, input: &Input) -> Result<Writing, Stop> {
    let text = Text::open(call, &input.path)?;
    let path = &text.place.shown;
    if let Some(version) = &input.version
        && !text.is_at(version)
    {
        return Err(Stop::Refused(format!(
            "Nothing has happened: {path} is another one than when you have read it. Read it again."
        )));
    }
    let is_there = text.place.about.is_some();
    let change = match (&input.text, &input.old, &input.new) {
        (Some(_), None, None) if is_there && input.version.is_none() => {
            return Err(Stop::Refused(format!(
                "Nothing has happened: {path} is there already. Read it with files.read and give its \
                 version, or change only a passage with old and new."
            )));
        }
        (Some(text), None, None) => Change::Whole(text),
        (None, Some(old), Some(new)) if is_there => Change::Passage { old, new },
        (None, Some(_), Some(_)) => {
            return Err(Stop::Refused(format!(
                "There is no {path}. files.list shows what there is."
            )));
        }
        _ => {
            return Err(Stop::refused(
                "Give either text, the whole new content, or old and new.",
            ));
        }
    };
    let new = edit::edit(&text.old, change, mask(call, &text.rules, &text.place.name));
    let new = new.map_err(no_edit)?;
    text.becomes(call, new)
}

impl Own for Write {
    type Input = Input;
    type Output = Written;

    fn tool() -> Tool {
        let text = "Writes a text file: a new one, a whole one, or another text for one \
            passage. The old version is kept for undo.run. <hidden> stands for a secret you do not see: \
            leave its line as it is, and the secret stays. Most plugins read a file only after a \
            restart. Not for programs, which plugins.install puts in, nor for loaded worlds. \
            A person has to agree.";
        Tool::danger("files.write", text)
            .title("Write a file")
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(call, input)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Written>, Stop> {
        let writing = plan(call, &input)?;
        // Another one may have changed it a moment before.
        call.still_fits(&writing.question(call))?;
        Ok(writing.write(call)?.into())
    }
}
