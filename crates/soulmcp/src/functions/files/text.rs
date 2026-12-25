//! Writes a text file: what is refused, what a person reads, and the change itself.

use std::io::Write as _;

use soulkit_api::record;
use soulmcp_core::files::edit::{Edited, NoEdit, is_whole};
use soulmcp_core::files::options::guarded_changes;
use soulmcp_core::files::rules::{is_program, is_secret_file};
use soulmcp_core::files::{Kind, Place, Rules};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::undo::room::{Room, day, until};
use super::change::{Change, Staged, change};
use super::{content, guarded, may_guarded, rules, version, wrong};

record! {
    /// What has happened, or would happen.
    pub struct Written {
        /// The file.
        path: String,
        /// Whether it is new.
        is_new: bool = false,
        /// What is different: `-12` was line 12 and goes, `+12` is line 12 now. Secrets stay hidden.
        changes: Vec<String>,
        /// Until when undo.run can bring the old version back. It goes earlier if its room is needed.
        kept_until: Option<String>,
        /// What was kept until now and goes for good, since its room is needed.
        gone_for_good: Vec<String> = Vec::new(),
        /// What else you should know.
        note: Option<String>,
        /// The version for the next files.write.
        version: Option<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

/// A text file, or where one will be.
#[derive(Debug)]
pub struct Text {
    pub rules: Rules,
    pub place: Place,
    /// What is in it; empty for a new one.
    pub old: String,
}

impl Text {
    /// Opens one that the key may read and change.
    pub fn open(call: &Call<'_>, path: &str) -> Result<Self, Stop> {
        let rules = rules(call)?;
        let mut place = rules.find(path, true).map_err(wrong)?;
        rules.may_change(&place).map_err(wrong)?;
        if is_program(&place.name) {
            return Err(Stop::Refused(format!(
                "{} is a program by its name. plugins.install puts plugins where they belong.",
                place.shown
            )));
        }
        if !rules.sees_secrets && is_secret_file(&place.name) && place.about.is_none() {
            return Err(Stop::Refused(format!(
                "{} would be a file that is nothing but a secret. A person makes it.",
                place.shown
            )));
        }
        rules.may_read(&place).map_err(wrong)?;
        let mut old = String::new();
        match &place.about {
            None => {}
            Some(about) if about.kind == Kind::File => {
                let (text, about) = content(&place.folder, &place.name)?;
                old = text;
                // What was read counts, also if it was changed between the two looks.
                place.about = Some(about);
            }
            Some(_) => return Err(Stop::Refused(format!("{} is no file.", place.shown))),
        }
        Ok(Self { rules, place, old })
    }

    /// Whether it is still as the agent has read it.
    pub fn is_at(&self, version_read: &str) -> bool {
        let about = self.place.about.as_ref();
        about.is_some_and(|about| version(about) == version_read.trim())
    }

    /// Looks whether it can become this.
    pub fn becomes(self, call: &Call<'_>, new: Edited) -> Result<Writing, Stop> {
        let Self { rules, place, old } = self;
        // If only what is hidden is the same, it must not find out: it could guess on.
        if new.is_same && place.about.is_some() {
            let why = format!("Nothing has happened: {} says that already.", place.shown);
            return Err(Stop::Refused(why));
        }
        if new.text.contains('\0') {
            return Err(Stop::refused(
                "Nothing has happened: a text has no letter 0.",
            ));
        }
        is_whole(&place.name, &old, &new.text).map_err(Stop::Refused)?;
        let file = rules.settings(&place);
        if let Some(file) = file
            && !may_guarded(call)
        {
            if new.has_secret {
                guarded(&[format!("a secret in {}", place.shown)])?;
            }
            guarded(&guarded_changes(file, &old, &new.text))?;
        }
        let bytes = old.len() as u64;
        let room = match &place.about {
            Some(_) => Room::new(call, &place.shown, bytes)?,
            None => Room::default(),
        };
        let note = if let Some(world) = rules.loaded(&place) {
            Some(format!(
                "The world {world} is loaded, so the server may write over this at any moment."
            ))
        } else {
            file.map(|_| {
                "It counts from the next start of the server on. server.set changes a few settings \
                 at once."
                    .to_owned()
            })
        };
        Ok(Writing {
            place,
            new,
            bytes,
            room,
            note,
        })
    }
}

/// What the agent is told when its change does not fit.
#[allow(clippy::needless_pass_by_value, reason = "`map_err` gives it away")]
pub fn no_edit(why: NoEdit) -> Stop {
    Stop::Refused(why.why())
}

/// A file that will be written.
#[derive(Debug)]
pub struct Writing {
    place: Place,
    new: Edited,
    bytes: u64,
    room: Room,
    note: Option<String>,
}

impl Writing {
    /// What a person reads. They agree for the file as it is now.
    pub fn question(&self, call: &Call<'_>) -> Question {
        let (path, new) = (&self.place.shown, &self.new);
        let text = match &self.place.about {
            Some(_) => format!(
                "Change the file {path}: {} lines go, {} come. The old version is kept until {}, and \
                 can be brought back until then.",
                new.gone,
                new.come,
                day(call)
            ),
            None => format!("Make the file {path} with {} lines.", new.come),
        };
        let about = self.place.about.as_ref();
        let old = about.map_or_else(|| "none".to_owned(), version);
        let question = Question::from(text).with_words(&new.lines.join(" "));
        self.room
            .ask(question.with_facts([format!("{path} {old}")]))
    }

    /// Writes it, or only says what would happen.
    pub fn write(self, call: &Call<'_>) -> Result<Written, Stop> {
        let Self {
            place,
            new,
            bytes,
            room,
            note,
        } = self;
        let is_new = place.about.is_none();
        let mut written = Written {
            path: place.shown.clone(),
            is_new,
            changes: new.lines,
            kept_until: (!is_new).then(|| until(call)),
            gone_for_good: room.names(),
            note,
            version: None,
            undo: None,
        };
        if call.is_preview {
            return Ok(written);
        }
        call.take_bytes(new.text.len() as u64)?;
        let text = new.text;
        let staged = Staged::new(|file| {
            let wrote = file.write_all(text.as_bytes());
            wrote.map_err(|error| Stop::Failed(format!("Nothing has happened: {error}.")))
        })?;
        let path = written.path.clone();
        let old = (!is_new)
            .then(|| rules(call)?.there(&path, false).map_err(wrong))
            .transpose()?;
        if let Some(old) = &old
            && old.about != place.about
        {
            let why = format!("Nothing has happened: {path} has changed just now. Read it again.");
            return Err(Stop::Refused(why));
        }
        let about = if is_new {
            format!("The file {path} was made.")
        } else {
            format!("The file {path} was changed.")
        };
        let number = staged.comes(|coming| {
            change(
                call,
                Change {
                    about,
                    gone: old.as_ref(),
                    bytes,
                    comes: Some((coming, place)),
                    named: &room.numbers(),
                },
            )
        })?;
        written.undo = Some(number);
        let now = rules(call)?.find(&path, false).ok();
        written.version = now.and_then(|now| Some(version(now.about.as_ref()?)));
        Ok(written)
    }
}
