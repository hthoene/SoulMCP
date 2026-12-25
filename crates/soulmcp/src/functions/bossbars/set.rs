use serde::{Deserialize, Serialize};
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::bossbar::{BarColor, BarStyle, KeyedBarState, KeyedBossBar};
use soulkit_server::sdk::{Result as SdkResult, Text, Uuid};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::players::{Known, ids, in_game, online, question};
use super::super::tick::failed;
use super::super::undo;
use super::super::voice::clean;
use super::super::{Own, Reply};
use super::{COLORS, PARTS};

const LETTERS: usize = 100;

record! {
    /// The bar. What is left out stays as it is.
    pub struct Input {
        /// Its id, one word such as `event`. With one of bossbars.list that bar changes.
        id: String,
        /// What stands above it. A new bar needs it.
        text: Option<String>,
        /// How far it is filled, from 0 to `max`.
        value: Option<i32>,
        /// The value at which it is full; 100 for a new one.
        max: Option<i32>,
        /// `blue`, `green`, `pink`, `purple`, `red`, `white` or `yellow`.
        color: Option<String>,
        /// Into how many parts it is divided: 1, 6, 10, 12 or 20.
        parts: Option<u32>,
        /// Only these players see it; without them a new one is for all in the game now, but not for
        /// those that join later.
        players: Option<Vec<String>>,
        /// Take the bar away.
        remove: bool = false,
    }
}

record! {
    /// The bar as it is now.
    pub struct Answer {
        /// Its id.
        id: String,
        /// Whether it is there.
        exists: bool,
        /// How many players it is shown to.
        shown_to: u32,
        /// Those who are not in the game.
        not_online: Vec<String>,
        /// The number with which undo.run makes it what it was.
        undo: Option<u64>,
    }
}

pub struct Set;

/// A bar with all it is.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Bar {
    text: String,
    value: i32,
    max: i32,
    color: u32,
    style: u32,
    is_visible: bool,
    players: Vec<String>,
}

impl Bar {
    /// The bar with this id as it is, if there is one.
    pub fn now(id: &str) -> SdkResult<Option<Self>> {
        let all = KeyedBossBar::all()?;
        let Some(bar) = all.into_iter().find(|bar| bar.key() == id) else {
            return Ok(None);
        };
        let (state, players) = (bar.state()?, bar.players()?);
        Ok(Some(Self {
            text: bar.name()?.as_str().to_owned(),
            value: state.value,
            max: state.max,
            color: state.color.to_raw(),
            style: state.style.to_raw(),
            is_visible: state.visible,
            players: players.iter().map(|id| written(*id)).collect(),
        }))
    }

    /// Makes a bar what it was; `None` takes it away.
    pub fn put(id: &str, bar: Option<&Self>) -> SdkResult<()> {
        let now = Self::now(id)?;
        let of = KeyedBossBar::of(id);
        let Some(bar) = bar else {
            return now.map_or(Ok(()), |_| of.remove());
        };
        let text = Text::json(bar.text.as_str());
        match &now {
            Some(now) if now.text == bar.text => {}
            Some(_) => of.set_name(text)?,
            None => {
                KeyedBossBar::create(id, text)?;
            }
        }
        of.set_state(&KeyedBarState {
            value: bar.value,
            max: bar.max,
            color: BarColor::from_raw(bar.color),
            style: BarStyle::from_raw(bar.style),
            visible: bar.is_visible,
        })?;
        let before = now.map(|now| now.players).unwrap_or_default();
        let id_of = |text: &String| soulkit::uuid::read(text).map(Uuid::from_u128);
        for gone in before.iter().filter(|one| !bar.players.contains(one)) {
            if let Some(id) = id_of(gone) {
                of.hide(id)?;
            }
        }
        for new in bar.players.iter().filter(|one| !before.contains(one)) {
            if let Some(id) = id_of(new) {
                // Whoever has left meanwhile sees nothing.
                let _ = of.show(id);
            }
        }
        Ok(())
    }
}

fn written(id: Uuid) -> String {
    soulkit::uuid::write(id.to_u128())
}

/// The whole id: without a part before the `:` it is one of ours.
fn whole(id: &str) -> Result<String, Stop> {
    let id = id.trim().to_lowercase();
    let (space, path) = id.split_once(':').unwrap_or(("soulmcp", id.as_str()));
    let is_fine = |part: &str, more: &str| {
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || more.contains(c);
        !part.is_empty() && part.len() <= 64 && part.chars().all(fits)
    };
    if is_fine(space, "_-.") && is_fine(path, "_-./") {
        return Ok(format!("{space}:{path}"));
    }
    Err(Stop::refused(
        "id has to be one word of the letters a to z, digits, _ and -.",
    ))
}

/// What the bar is before and after, and who has to agree.
struct Plan {
    id: String,
    before: Option<Bar>,
    after: Option<Bar>,
    /// Who sees something new.
    reached: Vec<Known>,
    not_online: Vec<String>,
    words: Option<String>,
}

fn plan(input: &Input) -> Result<Plan, Stop> {
    let id = whole(&input.id)?;
    let before = Bar::now(&id).map_err(failed)?;
    let words = input.text.as_deref();
    let words = words.map(|text| clean(text, "text", LETTERS)).transpose()?;
    if input.remove {
        if before.is_none() {
            return Err(Stop::Refused(format!("There is no bar {id}.")));
        }
        return Ok(Plan {
            id,
            before,
            after: None,
            reached: Vec::new(),
            not_online: Vec::new(),
            words: None,
        });
    }
    let mut bar = match (&before, &words) {
        (Some(bar), _) => bar.clone(),
        (None, None) => {
            return Err(Stop::Refused(format!(
                "There is no bar {id}. A new one needs text."
            )));
        }
        (None, Some(_)) => Bar {
            text: String::new(),
            value: 100,
            max: 100,
            color: BarColor::White.to_raw(),
            style: BarStyle::Progress.to_raw(),
            is_visible: true,
            players: Vec::new(),
        },
    };
    if let Some(text) = &words {
        bar.text = serde_json::Value::from(text.as_str()).to_string();
    }
    bar.max = input.max.unwrap_or(bar.max);
    if bar.max < 1 {
        return Err(Stop::refused("max has to be 1 or more."));
    }
    bar.value = match input.value {
        Some(value) if !(0..=bar.max).contains(&value) => {
            return Err(Stop::Refused(format!("value goes from 0 to {}.", bar.max)));
        }
        Some(value) => value,
        None => bar.value.min(bar.max),
    };
    if let Some(name) = &input.color {
        let found = COLORS.iter().find(|(color, _)| color == name);
        let (_, color) = found.ok_or_else(|| {
            let all: Vec<_> = COLORS.iter().map(|(color, _)| *color).collect();
            Stop::Refused(format!("A bar can be {}.", all.join(", ")))
        })?;
        bar.color = color.to_raw();
    }
    if let Some(parts) = input.parts {
        let found = PARTS.iter().find(|(many, _)| *many == parts);
        let (_, style) =
            found.ok_or_else(|| Stop::refused("A bar can have 1, 6, 10, 12 or 20 parts."))?;
        bar.style = style.to_raw();
    }
    let (there, not_online) = match &input.players {
        Some(names) => in_game(names)?,
        None if before.is_none() => (online()?, Vec::new()),
        None => (Vec::new(), Vec::new()),
    };
    if input.players.is_some() || before.is_none() {
        bar.players = ids(&there);
    }
    Ok(Plan {
        id,
        before,
        after: Some(bar),
        reached: there,
        not_online,
        words,
    })
}

impl Own for Set {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Shows a boss bar at the top of the screen, such as the progress of an event or a \
            countdown, changes it or takes it away. undo.run makes it what it was.";
        Tool::change("bossbars.set", text)
            .title("Show a boss bar")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(input)?;
        let text = match (&plan.before, &plan.after) {
            (_, None) => format!("Take away the boss bar {}.", plan.id),
            (None, _) if input.players.is_none() => {
                format!("Show everybody the boss bar {}.", plan.id)
            }
            (None, _) => format!("Show the boss bar {}.", plan.id),
            (Some(_), _) => format!("Change the boss bar {}.", plan.id),
        };
        let mut asked = Question::from(text);
        if let Some(words) = &plan.words {
            asked = asked.with_words(words);
        }
        // For everybody it is no more than a word in the chat.
        if input.players.is_none() {
            return Ok(Some(asked));
        }
        question(call, ids(&plan.reached), asked)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(&input)?;
        let kept = call.can_undo(New {
            about: format!("The boss bar {}", plan.id),
            how: undo::bossbar(&plan.id, plan.before.as_ref()),
            kept_bytes: None,
        })?;
        Bar::put(&plan.id, plan.after.as_ref()).map_err(failed)?;
        let undo = Some(kept.has_happened());
        let players = plan.after.as_ref().map_or(0, |bar| bar.players.len());
        let answer = Answer {
            id: plan.id,
            exists: plan.after.is_some(),
            shown_to: u32::try_from(players).unwrap_or(u32::MAX),
            not_online: plan.not_online,
            undo,
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_whole() {
        assert_eq!(whole("Event").ok().as_deref(), Some("soulmcp:event"));
        assert_eq!(whole("shop:sale").ok().as_deref(), Some("shop:sale"));
        for wrong in ["", "a b", "a:b:c", "§c", ":a"] {
            assert!(whole(wrong).is_err(), "{wrong}");
        }
    }
}
