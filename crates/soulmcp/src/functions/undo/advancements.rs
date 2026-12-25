//! The way back of an advancement: exactly the criteria that have changed change back.

use serde_json::{Value, json};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, New, Undo};

use super::super::advancements::set;
use super::super::players::{Known, ids, in_game, question};
use super::Way;

pub const WAY: Way = Way {
    kind: "advancement",
    check,
    back,
};

/// Taken back by taking these criteria away if they were given, or by giving them again.
pub fn advancement(who: &Known, id: &str, criteria: &[String], is_given: bool) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({
            "uuid": soulkit::uuid::write(who.id.to_u128()),
            "name": who.name,
            "advancement": id,
            "criteria": criteria,
            "given": is_given,
        }),
    }
}

fn who(data: &Value) -> Result<Known, Stop> {
    let name = data["name"].as_str().unwrap_or_default();
    let (id, gone) = (data["uuid"].as_str().unwrap_or_default(), || {
        Stop::Refused(format!(
            "{name} is not in the game. Try again when they are."
        ))
    });
    let (there, _) = in_game(&[id.to_owned()]).map_err(|_| gone())?;
    there.into_iter().next().ok_or_else(gone)
}

fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    let who = who(data)?;
    let text = format!("This changes the advancements of {}.", who.name);
    question(call, ids(&[who]), text.into())
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let who = who(data)?;
    let id = data["advancement"].as_str().unwrap_or_default();
    let criteria = data["criteria"].as_array().into_iter().flatten();
    let criteria = criteria.filter_map(|one| one.as_str().map(str::to_owned));
    let criteria: Vec<_> = criteria.collect();
    let is_given = data["given"] != true;
    let kept = call.can_undo(New {
        about: format!("Taken back: {}", undo.new.about),
        how: advancement(&who, id, &criteria, is_given),
        kept_bytes: None,
    })?;
    set(call, who.id, id, criteria, is_given)?;
    kept.has_happened();
    Ok(None)
}
