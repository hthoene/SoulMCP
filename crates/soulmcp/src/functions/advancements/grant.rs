use std::collections::BTreeSet;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{Player, Uuid};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::players::{Known, ids, question, world_of};
use super::super::tick::{failed, look};
use super::super::undo;
use super::super::{Own, Reply};
use super::{Advancement, all, obtained, who};

record! {
    /// Which advancement of whom.
    pub struct Input {
        /// The name or UUID of a player in the game.
        player: String,
        /// The id, such as `end/kill_dragon`.
        advancement: String,
        /// Take it away instead.
        revoke: bool = false,
    }
}

record! {
    /// What the player has now.
    pub struct Answer {
        /// The player.
        player: String,
        /// The id of the advancement.
        advancement: String,
        /// Whether the player has it now.
        done: bool,
        /// The number with which undo.run makes it what it was. What it gave, such as experience,
        /// stays.
        undo: Option<u64>,
    }
}

pub struct Grant;

/// The one advancement that is meant.
fn meant(name: &str) -> Result<Advancement, Stop> {
    let name = name.trim().to_lowercase();
    let id = if name.contains(':') {
        name.clone()
    } else {
        format!("minecraft:{name}")
    };
    let mut all = all().map_err(failed)?;
    let place = all.iter().position(|one| one.id == id);
    let place = place.ok_or_else(|| {
        Stop::Refused(format!(
            "There is no advancement {name}. advancements.list with search finds it."
        ))
    })?;
    Ok(all.swap_remove(place))
}

/// Gives a player criteria or takes them away, in the tick of their world.
pub fn set(
    call: &Call<'_>,
    who: Uuid,
    advancement: &str,
    criteria: Vec<String>,
    is_given: bool,
) -> Result<(), Stop> {
    let world = world_of(call, Player::new(who)).ok_or_else(|| {
        Stop::refused("The player is not in the game, or in a world your key may not touch.")
    })?;
    let id = advancement.to_owned();
    look(call, world.0, move |ctx, _| {
        let player = ctx.player(who);
        for one in &criteria {
            player.set_advancement(&id, one, is_given)?;
        }
        Ok(())
    })
}

struct Plan {
    who: Known,
    advancement: Advancement,
    /// The criteria that change.
    changes: Vec<String>,
}

fn plan(call: &Call<'_>, input: &Input) -> Result<Plan, Stop> {
    let who = who(&input.player)?;
    let advancement = meant(&input.advancement)?;
    let has = obtained(call, who.id)?;
    let has = has.get(&advancement.id).cloned().unwrap_or_default();
    let mut changes = advancement.criteria.clone();
    changes.retain(|one| has.contains(one) == input.revoke);
    if changes.is_empty() {
        let is = if input.revoke { "does not have" } else { "has" };
        return Err(Stop::Refused(format!(
            "{} {is} {} already.",
            who.name, advancement.id
        )));
    }
    Ok(Plan {
        who,
        advancement,
        changes,
    })
}

impl Own for Grant {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Gives a player an advancement or takes it away. As in the game everybody may read of it in the \
            chat, and the player gets what it gives. undo.run restores the progress from before.";
        Tool::change("advancements.grant", text)
            .title("Give an advancement")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let (who, id) = (&plan.who.name, &plan.advancement.id);
        let text = if input.revoke {
            format!("Take the advancement {id} from {who}.")
        } else {
            format!("Give {who} the advancement {id}.")
        };
        question(call, ids(std::slice::from_ref(&plan.who)), text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let id = plan.advancement.id.clone();
        let is_given = !input.revoke;
        let kept = call.can_undo(New {
            about: format!("The advancement {id} of {}", plan.who.name),
            how: undo::advancement(&plan.who, &id, &plan.changes, is_given),
            kept_bytes: None,
        })?;
        set(call, plan.who.id, &id, plan.changes, is_given)?;
        let undo = Some(kept.has_happened());
        let has = obtained(call, plan.who.id).unwrap_or_default();
        let has: BTreeSet<_> = has.get(&id).cloned().unwrap_or_default();
        let answer = Answer {
            player: plan.who.name,
            done: plan.advancement.is_done(&has),
            advancement: id,
            undo,
        };
        Ok(answer.into())
    }
}
