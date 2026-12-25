use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;
use soulmcp_core::worlds::{can_move, size};

use super::super::players::{Known, ids, listed, names};
use super::super::undo::{
    self,
    room::{Room, day, megabytes, until},
};
use super::super::{Own, Reply};
use super::extra::{self, Extra, alone};
use crate::heard;

record! {
    /// Which world.
    pub struct Input {
        /// Its name, from worlds.list.
        world: String,
    }
}

record! {
    /// What has happened, or would happen.
    pub struct Answer {
        /// The world.
        name: String,
        /// How large it is.
        size_mb: u64,
        /// Players who were in it and are now where the main world begins.
        moved_players: Vec<String>,
        /// Until when undo.run can bring it back. It goes earlier if its room is needed.
        kept_until: String,
        /// What was kept until now and goes for good, since its room is needed.
        gone_for_good: Vec<String>,
        /// The number for undo.run.
        undo: Option<u64>,
    }
}

pub struct Delete;

/// What deleting a world means.
struct Plan {
    extra: Extra,
    bytes: u64,
    players: Vec<Known>,
    room: Room,
}

impl Plan {
    /// What a person reads. They agree to those who are inside now, and to what goes for good now.
    fn question(&self, call: &Call<'_>) -> Question {
        let inside = match self.players.as_slice() {
            [] if self.extra.world.is_none() => "it is not loaded".to_owned(),
            [] => "nobody is in it".to_owned(),
            players => {
                let names = listed(&names(players));
                format!("players in it, who go to the main world: {names}")
            }
        };
        let day = day(call);
        let text = format!(
            "Delete the world {}: {} MB, {inside}. It is kept until {day}, and can be brought \
             back until then.",
            self.extra.name,
            megabytes(self.bytes),
        );
        let question = Question::from(text).with_facts(ids(&self.players));
        self.room.ask(question)
    }
}

impl Own for Delete {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Deletes a world with everything in it. Players go to the main world. Its folder is \
            kept for a while, so that undo.run brings it back whole. The main world with its nether \
            and end cannot be deleted. A person has to agree.";
        Tool::danger("worlds.delete", text)
            .title("Delete a world")
            .preview()
            .undo()
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        Ok(Some(plan(call, &input.world)?.question(call)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let _alone = alone()?;
        let plan = plan(call, &input.world)?;
        // Whoever was deleted a moment before this one has changed what goes.
        call.still_fits(&plan.question(call))?;
        let mut answer = Answer {
            name: plan.extra.name.clone(),
            size_mb: megabytes(plan.bytes),
            moved_players: names(&plan.players),
            kept_until: until(call),
            gone_for_good: plan.room.names(),
            undo: None,
        };
        if call.is_preview {
            return Ok(answer.into());
        }
        if let Some(world) = plan.extra.world {
            answer.moved_players = extra::unload(call, &plan.extra, world)?;
        }
        match keep(call, &plan.extra, plan.bytes, &plan.room.numbers()) {
            Ok(number) => answer.undo = Some(number),
            Err(why) => {
                // It is as whole as before, and should be as loaded.
                let is_back = plan.extra.world.is_none() || extra::load(call, &plan.extra).is_ok();
                return Err(match why {
                    Stop::Refused(why) | Stop::Failed(why) if !is_back => Stop::Failed(format!(
                        "The world is not deleted, but it is not loaded any more: worlds.load \
                         loads it. {why}"
                    )),
                    why => why,
                });
            }
        }
        Ok(answer.into())
    }
}

/// Moves a world that is not loaded to where it is kept, and answers the number to undo it. Only the
/// `named` entries may go for its room.
fn keep(call: &Call<'_>, extra: &Extra, bytes: u64, named: &[u64]) -> Result<u64, Stop> {
    let new = New {
        about: format!(
            "The world {} ({} MB) was deleted.",
            extra.name,
            megabytes(bytes)
        ),
        how: undo::world(extra),
        kept_bytes: Some(bytes),
    };
    let kept = call.can_undo_instead(new, named)?;
    let from = extra::server()?.join(&extra.folder);
    extra::move_folder(call, &extra.id, &from, &kept.folder().join(undo::KEPT))?;
    Ok(kept.has_happened())
}

/// Looks whether a world can be deleted, and at what that means.
fn plan(call: &Call<'_>, name: &str) -> Result<Plan, Stop> {
    let extra = extra::find(call, name)?;
    extra::is_free(&extra)?;
    if heard::is_backup_running() {
        return Err(Stop::refused(
            "A backup is running. Try again when it is done.",
        ));
    }
    let failed = |error| Stop::Failed(format!("The folder of the world: {error}."));
    let folder = extra::server()?.join(&extra.folder);
    let undos = &call.gate.undos;
    let place = undos.place().map_err(failed)?;
    if let Err(why) = can_move(&folder, place).map_err(failed)? {
        return Err(Stop::Refused(format!(
            "{} cannot be deleted: {why}.",
            extra.name
        )));
    }
    if let Some(other) = extra::inside(&extra) {
        let why = format!("{other} lies in the same folder and would go along.");
        return Err(Stop::Refused(why));
    }
    let bytes = size(&folder).map_err(failed)?;
    let room = Room::new(call, &extra.name, bytes)?;
    let players = extra.world.map(extra::players).unwrap_or_default();
    Ok(Plan {
        extra,
        bytes,
        players,
        room,
    })
}
