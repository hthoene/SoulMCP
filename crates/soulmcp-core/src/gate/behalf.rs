//! For whom a call changes something, where, and how much: the player who trusts the agent, the area
//! of its key, and the blocks it may change.

use std::time::Instant;

use serde_json::Value;
use soulkit_api::tools::{Bound, Class, FOR, Tool};

use super::{Call, Gate};
use crate::area::Area;
use crate::register::Function;
use crate::told::{Question, Stop};
use crate::trust::Person;
use crate::usage::Blocks;
use crate::view::View;

/// Whether a function keeps to this if a call is bound to it.
pub fn heeds(tool: &Tool, bound: &Bound) -> bool {
    tool.heeds.contains(bound)
}

/// The question, with the player it is about.
pub(super) fn about(question: Question, player: Option<&Person>) -> Question {
    let Some(player) = player else {
        return question;
    };
    let text = format!("For the player {}: {}", player.name, question.text);
    Question { text, ..question }
}

/// Why a key with an area may not call a function at all: it changes something in a world and would
/// pass over the area.
pub(super) fn passes_over(view: &View, function: &Function) -> Option<String> {
    let area = view.key.area.as_ref()?;
    let tool = &function.tool;
    let has_place = tool.input.worlds().next().is_some() || !tool.heeds.is_empty();
    let is_free = function.plugin.is_none()
        || tool.class == Class::Read
        || !has_place
        || heeds(tool, &Bound::Area);
    (!is_free).then(|| {
        format!(
            "Your key may only build within {area}, and this function of another plugin cannot \
             keep to that. Nothing has happened."
        )
    })
}

impl Gate {
    /// Takes the player out of the input for whom a call is, if its function knows that. Only one who
    /// is in the game and trusts exactly this key; an agent does not learn which of it is missing.
    pub(super) fn for_whom(
        &self,
        id: &str,
        tool: &Tool,
        given: &mut Value,
    ) -> Result<Option<Person>, String> {
        let fields = given
            .as_object_mut()
            .filter(|_| heeds(tool, &Bound::Player));
        let name = match fields.and_then(|fields| fields.remove(FOR)) {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(name)) => name,
            Some(_) => return Err(format!("{FOR} has to be the name of a player.")),
        };
        let player = self.trusts.find(id, &name);
        player.map(Some).ok_or_else(|| {
            let name = crate::hide::line(&name, 40);
            format!(
                "Nothing has happened: no player {name} in the game lets you build on their behalf. \
                 They allow it themself with /soulmcp trust and the name of your key, and they can \
                 end it, as leaving does. Only they can. Do not do it without `for` instead: ask them."
            )
        })
    }
}

impl Call<'_> {
    /// Refuses a place outside of the area of the key.
    pub fn keeps_to_area(&self, world: &str, at: [i32; 3]) -> Result<(), Stop> {
        match &self.view.key.area {
            Some(area) if !area.has(world, at) => Err(outside(area)),
            _ => Ok(()),
        }
    }

    /// Whether a place is in the area of the key.
    pub fn is_in_area(&self, world: &str, at: [i32; 3]) -> bool {
        self.keeps_to_area(world, at).is_ok()
    }

    /// Takes the blocks the call may change. `None` if there is no limit.
    pub fn blocks(&self) -> Result<Option<Blocks<'_>>, Stop> {
        let (own, limits) = (self.view.key.limits(), &self.settings().limits);
        let taken = self.usage.blocks(own, limits, Instant::now());
        taken.map_err(|full| Stop::Refused(full.why()))
    }

    /// How many blocks the key may still change within this hour; `None` for any number.
    pub fn blocks_left(&self) -> Option<u64> {
        let (own, limits) = (self.view.key.limits(), &self.settings().limits);
        self.usage.blocks_left(own, limits, Instant::now())
    }

    /// The players in the game who trust the key.
    pub fn trusted_by(&self) -> Vec<Person> {
        let all = self.gate.trusts.all().into_iter();
        all.filter(|(id, _)| id == self.id)
            .map(|(_, who)| who)
            .collect()
    }

    /// Whether the player it is for still wants that.
    pub(super) fn is_trusted(&self) -> bool {
        let mut player = self.player.iter();
        player.all(|player| self.gate.trusts.holds(self.id, player.id))
    }
}

fn outside(area: &Area) -> Stop {
    Stop::Refused(format!(
        "Nothing has happened: your key may only build within {area}."
    ))
}
