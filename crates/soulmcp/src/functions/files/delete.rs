use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::files::{Kind, Place};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::undo::room::{Room, day, until};
use super::super::{Own, Reply};
use super::change::{Change, change};
use super::{guarded, may_guarded, rules, size_of, version, wrong};

record! {
    /// What to delete.
    pub struct Input {
        /// The file or folder by its path. Of a link only the link goes.
        path: String,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// The file or folder.
        path: String,
        /// Its bytes, with everything in it.
        bytes: u64,
        /// Until when undo.run can bring it back. It goes earlier if its room is needed.
        kept_until: String,
        /// What was kept until now and goes for good, since its room is needed.
        gone_for_good: Vec<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Delete;

struct Plan {
    place: Place,
    bytes: u64,
    room: Room,
}

impl Plan {
    fn question(&self, call: &Call<'_>) -> Question {
        let path = &self.place.shown;
        let what = if self.place.is(Kind::Folder) {
            "the folder with everything in it"
        } else {
            "the file"
        };
        let text = format!(
            "Delete {what}: {path}, {} KB. It is kept until {}, and can be brought back until then.",
            self.bytes.div_ceil(1000),
            day(call)
        );
        let about = self.place.about.as_ref().map(version).unwrap_or_default();
        let question = Question::from(text).with_facts([format!("{path} {about}")]);
        self.room.ask(question)
    }
}

fn plan(call: &Call<'_>, path: &str) -> Result<Plan, Stop> {
    let rules = rules(call)?;
    let place = rules.there(path, false).map_err(wrong)?;
    rules.may_take(&place).map_err(wrong)?;
    if rules.settings(&place).is_some() && !may_guarded(call) {
        guarded(&[format!("the settings in {}", place.shown)])?;
    }
    let bytes = size_of(&place)?;
    let room = Room::new(call, &place.shown, bytes)?;
    Ok(Plan { place, bytes, room })
}

impl Own for Delete {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Deletes a file, or a folder with everything in it. It is kept for a \
            while, so that undo.run brings it back. The folder of a world is for worlds.delete. A \
            person has to agree.";
        Tool::danger("files.delete", text)
            .title("Delete a file or folder")
            .preview()
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(call, &input.path)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input.path)?;
        call.still_fits(&plan.question(call))?;
        let Plan { place, bytes, room } = plan;
        let mut answer = Answer {
            path: place.shown.clone(),
            bytes,
            kept_until: until(call),
            gone_for_good: room.names(),
            undo: None,
        };
        if !call.is_preview {
            let deleted = Change {
                about: format!("{} was deleted.", place.shown),
                gone: Some(&place),
                bytes,
                comes: None,
                named: &room.numbers(),
            };
            answer.undo = Some(change(call, deleted)?);
        }
        Ok(answer.into())
    }
}
