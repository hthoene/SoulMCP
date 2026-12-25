//! Players as agents name them: by name or UUID, in the game or not.

use std::fmt::Write as _;

use soulkit::command::players::NoPlayer;
use soulkit_server::sdk::{OfflinePlayer, Player, Uuid};
use soulkit_server::who;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::tick::failed;

/// Players or addresses in one call.
pub const MOST: usize = 100;
/// Names in a sentence, which people read in the chat.
const MOST_NAMES: usize = 10;

/// A player.
#[derive(Clone, Debug)]
pub struct Known {
    /// The id.
    pub id: Uuid,
    /// The name, or the id as text if nobody knows it.
    pub name: String,
}

impl Known {
    /// The player with this id.
    pub fn of(id: Uuid) -> Self {
        let name = who::name(id.to_u128());
        let name = name.unwrap_or_else(|| soulkit::uuid::write(id.to_u128()));
        Self { id, name }
    }
}

fn id(text: &str) -> Option<Uuid> {
    soulkit::uuid::read(text).map(Uuid::from_u128)
}

/// Everybody in the game.
pub fn online() -> Result<Vec<Known>, Stop> {
    let players = Player::online().map_err(failed)?.into_iter();
    let known = players.filter_map(|player| {
        let (id, name) = (player.uuid(), player.name().ok()?);
        Some(Known { id, name })
    });
    Ok(known.collect())
}

/// A player the server knows, without asking anybody else.
pub fn here(text: &str) -> Option<Known> {
    if let Some(id) = id(text) {
        let is_known = |id| {
            let player = OfflinePlayer::of(id);
            who::name(id.to_u128()).is_some() || player.has_played().unwrap_or(false)
        };
        return is_known(id).then(|| Known::of(id));
    }
    if let Some(online) = who::find(text) {
        let id = Uuid::from_u128(online.id);
        return Some(Known {
            id,
            name: online.name,
        });
    }
    let (player, name) = OfflinePlayer::find(text).ok()?;
    let id = player.uuid;
    Some(Known { id, name })
}

/// Any player there is, also one who has never been here. Mojang may be asked for that.
fn anywhere(text: &str) -> Result<Known, Stop> {
    if let Some(known) = here(text) {
        return Ok(known);
    }
    if let Some(id) = id(text) {
        return Ok(Known::of(id));
    }
    let known = who::known(text).map_err(|why| match why {
        NoPlayer::NoAnswer => Stop::Failed(format!(
            "Mojang does not say who {text} is at the moment. Try again later, or give the UUID."
        )),
        NoPlayer::Unknown => unknown(text),
    })?;
    let id = Uuid::from_u128(known.id);
    let name = known.name.unwrap_or_else(|| text.to_owned());
    Ok(Known { id, name })
}

/// Says that nobody has this name, and who has a similar one.
pub fn unknown(text: &str) -> Stop {
    let similar = matching(text).unwrap_or_default();
    let names: Vec<_> = similar.into_iter().map(|(who, _)| who.name).collect();
    Stop::Refused(if names.is_empty() {
        format!("There is no player {text}. players.find searches by a part of the name.")
    } else {
        format!(
            "There is no player {text}. Did you mean {}?",
            listed(&names)
        )
    })
}

/// Those who have been here and have this in their name, the best first, with when they were last
/// seen in milliseconds since 1970; 0 if that is not known.
pub fn matching(part: &str) -> Result<Vec<(Known, i64)>, Stop> {
    let part = part.to_lowercase();
    let mut all: Vec<_> = OfflinePlayer::all()
        .map_err(failed)?
        .into_iter()
        .map(|(player, name)| {
            let id = player.uuid;
            (Known { id, name }, player.last_seen)
        })
        .collect();
    // Those who are here for the first time are not saved yet.
    for new in online()? {
        if !all
            .iter()
            .any(|(who, _)| who.id.to_u128() == new.id.to_u128())
        {
            all.push((new, i64::MAX));
        }
    }
    all.retain(|(who, _)| who.name.to_lowercase().contains(&part));
    all.sort_by_key(|(who, seen)| {
        let name = who.name.to_lowercase();
        let rank = usize::from(name != part) + usize::from(!name.starts_with(&part));
        (rank, -*seen, name)
    });
    Ok(all)
}

/// Checks how many are named, and leaves out who is named twice.
fn each<T>(
    texts: &[String],
    mut find: impl FnMut(&str) -> Result<T, Stop>,
    is_same: impl Fn(&T, &T) -> bool,
) -> Result<Vec<T>, Stop> {
    if texts.len() > MOST {
        return Err(Stop::Refused(format!(
            "These are {} players, and {MOST} are the most for one call.",
            texts.len()
        )));
    }
    let mut found: Vec<T> = Vec::new();
    for text in texts {
        let one = find(text.trim())?;
        if !found.iter().any(|known| is_same(known, &one)) {
            found.push(one);
        }
    }
    Ok(found)
}

/// All of these, whether they have been here or not.
pub fn all(texts: &[String]) -> Result<Vec<Known>, Stop> {
    each(texts, anywhere, |a, b| a.id.to_u128() == b.id.to_u128())
}

/// Those of them who are in the game, and the names of the others. At least one has to be there.
pub fn in_game(texts: &[String]) -> Result<(Vec<Known>, Vec<String>), Stop> {
    if texts.is_empty() {
        return Err(Stop::refused("players is empty: name at least one."));
    }
    let find = |text: &str| {
        let known = match id(text) {
            Some(id) => Player::new(id).name().ok().map(|name| Known { id, name }),
            None => who::find(text).map(|player| Known {
                id: Uuid::from_u128(player.id),
                name: player.name,
            }),
        };
        Ok(known.ok_or_else(|| text.to_owned()))
    };
    let found = each(texts, find, |a, b| match (a, b) {
        (Ok(a), Ok(b)) => a.id.to_u128() == b.id.to_u128(),
        (Err(a), Err(b)) => a == b,
        _ => false,
    })?;
    let (mut there, mut away) = (Vec::new(), Vec::new());
    for one in found {
        match one {
            Ok(known) => there.push(known),
            Err(name) => away.push(name),
        }
    }
    if there.is_empty() {
        let are = if away.len() == 1 { "is" } else { "are" };
        return Err(Stop::Refused(format!(
            "{} {are} not in the game. players.list says who is.",
            listed(&away)
        )));
    }
    Ok((there, away))
}

/// Names in a sentence.
pub fn listed<T: AsRef<str>>(names: &[T]) -> String {
    let some = names.iter().take(MOST_NAMES).map(AsRef::as_ref);
    let some = some.collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(MOST_NAMES) {
        0 => some,
        more => format!("{some} and {more} more"),
    }
}

/// Their names.
pub fn names(players: &[Known]) -> Vec<String> {
    players.iter().map(|who| who.name.clone()).collect()
}

/// Their ids as text.
pub fn ids(players: &[Known]) -> Vec<String> {
    let id = |who: &Known| soulkit::uuid::write(who.id.to_u128());
    players.iter().map(id).collect()
}

/// The question for something that is done to these players, each by their id: a person has to agree
/// if there are more than the settings allow, together with those from the calls before. A yes counts
/// for them and nobody else.
pub fn question(
    call: &Call<'_>,
    players: Vec<String>,
    mut question: Question,
) -> Result<Option<Question>, Stop> {
    let most = call.settings().confirm.players as usize;
    let (reached, minutes) = call.reaches(&players);
    let is_one_of_many = players.len() <= most;
    question.players = players;
    if reached <= most || question.players.is_empty() {
        return Ok(Some(question));
    }
    if is_one_of_many {
        let _ = write!(
            question.text,
            " With this the agent reaches {reached} players within {minutes} minutes."
        );
    }
    Err(Stop::Ask(question))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_does_not_list_a_hundred_names() {
        let names: Vec<_> = (1..=12).map(|number| format!("P{number}")).collect();
        assert_eq!(listed(&names[..2]), "P1, P2");
        assert!(listed(&names).ends_with("P10 and 2 more"));
    }
}
