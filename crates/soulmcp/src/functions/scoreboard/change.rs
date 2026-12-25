use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulkit_server::sdk::scoreboard::{DisplaySlot, Objective, RenderType, Team, TeamColor};
use soulkit_server::sdk::{Result as SdkResult, Text};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::players::{Known, here, ids, listed, question};
use super::super::strangers::clean as shown;
use super::super::tick::failed;
use super::super::undo;
use super::super::voice::clean;
use super::super::{Own, Reply};
use super::kept::{Before, objective, team};

/// Scores or members in one call.
const MOST: usize = 100;
/// Letters of a name.
const LETTERS: usize = 64;

words! {
    /// What to do.
    pub enum Action {
        /// Gives `players` this `score` in an objective.
        SetScore = "set-score",
        /// Takes `players` out of an objective.
        ResetScore = "reset-score",
        /// Makes an objective or changes it: `display`, `slot`.
        SetObjective = "set-objective",
        /// Removes an objective with its scores.
        RemoveObjective = "remove-objective",
        /// Makes a team or changes it: `display`, `color`, `prefix`, `suffix`, `friendly-fire`.
        SetTeam = "set-team",
        /// Removes a team. Its members stay as they are.
        RemoveTeam = "remove-team",
        /// Puts `players` into a team. They leave the one they are in.
        JoinTeam = "join-team",
        /// Takes `players` out of their teams.
        LeaveTeam = "leave-team",
    }
}

words! {
    /// Where players see an objective.
    pub enum Slot {
        /// On the right of the screen.
        Sidebar = "sidebar",
        /// Behind the names in the list of players.
        List = "list",
        /// Below the name of each player.
        BelowName = "below-name",
        /// Nowhere.
        None = "none",
    }
}

record! {
    /// What to change on the scoreboard. Each action takes only the fields it names.
    pub struct Input {
        /// What to do.
        action: Action,
        /// The short name of the objective, such as `kills`.
        objective: Option<String>,
        /// The short name of the team, such as `red`.
        team: Option<String>,
        /// Names of players. A name nobody has is just a line with a number.
        players: Option<Vec<String>>,
        /// The new score.
        score: Option<i32>,
        /// What players read as its name.
        display: Option<String>,
        /// What a new objective counts by itself, such as `deathCount` or `health`; without it only
        /// you count.
        criterion: Option<String>,
        /// In which slot players see the objective. Another one in it goes.
        slot: Option<Slot>,
        /// The color of a team, such as `dark_red`, or `none`.
        color: Option<String>,
        /// Stands before the names of the members.
        prefix: Option<String>,
        /// Stands behind them.
        suffix: Option<String>,
        /// Whether members can hurt each other.
        friendly_fire: Option<bool>,
    }
}

record! {
    /// What has changed.
    pub struct Answer {
        /// What was done.
        done: String,
        /// Names no player here has. They are just lines with a number.
        no_players: Vec<String>,
        /// The number with which undo.run takes it back.
        undo: Option<u64>,
    }
}

pub struct Change;

/// What a call wants, looked through.
struct Plan {
    /// In a sentence.
    about: String,
    /// The objective or the team.
    name: String,
    is_new: bool,
    holders: Vec<String>,
    /// What players will read, as they read it.
    display: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    /// Empty for none.
    color: Option<String>,
    /// Those of the holders who are players.
    known: Vec<Known>,
}

/// A name of the scoreboard, which is one word.
fn name(text: Option<&String>, field: &str) -> Result<String, Stop> {
    let text = text.map(|text| text.trim());
    let text = text.ok_or_else(|| Stop::Refused(format!("This action needs {field}.")))?;
    let is_word = !text.is_empty() && !text.contains(char::is_whitespace) && shown(text) == text;
    if !is_word || text.chars().count() > LETTERS || text.starts_with(['@', '*']) {
        return Err(Stop::Refused(format!(
            "{field} has to be one word of up to {LETTERS} letters without colors."
        )));
    }
    Ok(text.to_owned())
}

/// A text before or behind a name, with the blank between them.
fn beside(text: Option<&String>, field: &str) -> Result<Option<String>, Stop> {
    let Some(text) = text else {
        return Ok(None);
    };
    if text.trim().is_empty() {
        return Ok(Some(String::new()));
    }
    let blank = |is: bool| if is { " " } else { "" };
    Ok(Some(format!(
        "{}{}{}",
        blank(text.starts_with(' ')),
        clean(text, field, 32)?,
        blank(text.ends_with(' '))
    )))
}

/// Refuses fields that would do nothing.
fn only_its_own(input: &Input) -> Result<(), Stop> {
    let own: &[&str] = match &input.action {
        Action::SetScore => &["objective", "players", "score"],
        Action::ResetScore => &["objective", "players"],
        Action::SetObjective => &["objective", "display", "criterion", "slot"],
        Action::RemoveObjective => &["objective"],
        Action::SetTeam => &[
            "team",
            "display",
            "color",
            "prefix",
            "suffix",
            "friendly-fire",
        ],
        Action::RemoveTeam => &["team"],
        Action::JoinTeam => &["team", "players"],
        Action::LeaveTeam => &["players"],
        Action::Other(word) => {
            return Err(Stop::Refused(format!("There is no action {word}.")));
        }
    };
    let given = [
        ("objective", input.objective.is_some()),
        ("team", input.team.is_some()),
        ("players", input.players.is_some()),
        ("score", input.score.is_some()),
        ("display", input.display.is_some()),
        ("criterion", input.criterion.is_some()),
        ("slot", input.slot.is_some()),
        ("color", input.color.is_some()),
        ("prefix", input.prefix.is_some()),
        ("suffix", input.suffix.is_some()),
        ("friendly-fire", input.friendly_fire.is_some()),
    ];
    let mut foreign = given.iter().filter(|(field, _)| !own.contains(field));
    match foreign.find(|(_, is_given)| *is_given) {
        Some((field, _)) => Err(Stop::Refused(format!(
            "{} has no {field}. It takes {}.",
            input.action.word(),
            own.join(", ")
        ))),
        None => Ok(()),
    }
}

/// The names as the scoreboard has them, and whose ids are known.
fn holders(input: &Input) -> Result<(Vec<String>, Vec<Known>), Stop> {
    let texts = input.players.as_deref().unwrap_or_default();
    if texts.is_empty() || texts.len() > MOST {
        return Err(Stop::Refused(format!(
            "This action needs players: 1 to {MOST} names."
        )));
    }
    let (mut holders, mut known) = (Vec::new(), Vec::new());
    for text in texts {
        let mut holder = name(Some(text), "each of players")?;
        if let Some(player) = here(&holder) {
            holder.clone_from(&player.name);
            known.push(player);
        }
        if !holders.contains(&holder) {
            holders.push(holder);
        }
    }
    Ok((holders, known))
}

fn gone(what: &str, name: &str) -> Stop {
    Stop::Refused(format!(
        "There is no {what} {name}. scoreboard.read says which there are."
    ))
}

fn plan(input: &Input) -> Result<Plan, Stop> {
    only_its_own(input)?;
    let is_of_team = input.action.word().ends_with("team");
    let name = match (&input.action, is_of_team) {
        (Action::LeaveTeam, _) => String::new(),
        (_, true) => name(input.team.as_ref(), "team")?,
        (_, false) => name(input.objective.as_ref(), "objective")?,
    };
    let is_new = !name.is_empty()
        && if is_of_team {
            team(&name).map_err(failed)?.is_none()
        } else {
            objective(&name).map_err(failed)?.is_none()
        };
    let makes = matches!(input.action, Action::SetObjective | Action::SetTeam);
    if is_new && !makes {
        return Err(gone(if is_of_team { "team" } else { "objective" }, &name));
    }
    let needs_players = matches!(
        input.action,
        Action::SetScore | Action::ResetScore | Action::JoinTeam | Action::LeaveTeam
    );
    let (holders, known) = if needs_players {
        holders(input)?
    } else {
        Default::default()
    };
    let who = listed(&holders);
    let about = match &input.action {
        Action::SetScore => {
            let score = input.score;
            let score = score.ok_or_else(|| Stop::refused("This action needs score."))?;
            format!("{who}: {score} in {name}")
        }
        Action::ResetScore => format!("{who}: no score in {name}"),
        Action::SetObjective if is_new => format!("The new objective {name}"),
        Action::SetObjective => format!("The objective {name} changed"),
        Action::RemoveObjective => format!("The objective {name} removed"),
        Action::SetTeam if is_new => format!("The new team {name}"),
        Action::SetTeam => format!("The team {name} changed"),
        Action::RemoveTeam => format!("The team {name} removed"),
        Action::JoinTeam => format!("{who} in the team {name}"),
        Action::LeaveTeam | Action::Other(_) => format!("{who} without a team"),
    };
    let is_nothing = input.display.is_none()
        && input.slot.is_none()
        && input.color.is_none()
        && input.prefix.is_none()
        && input.suffix.is_none()
        && input.friendly_fire.is_none();
    if !is_new && input.criterion.is_some() {
        let why = "What an objective counts cannot change. Remove it and make it again.";
        return Err(Stop::refused(why));
    }
    if makes && !is_new && is_nothing {
        return Err(Stop::Refused(format!("Say what to change about {name}.")));
    }
    if let Some(Slot::Other(word)) = &input.slot {
        return Err(Stop::Refused(format!("There is no slot {word}.")));
    }
    let color = input.color.as_deref().map(|color| match color.trim() {
        "none" => Ok(String::new()),
        color => TeamColor::of(&color.replace([' ', '-'], "_"))
            .map(|color| color.name().to_owned())
            .ok_or_else(|| {
                Stop::Refused(format!(
                    "There is no color {color}. There are the 16 of the chat, such as dark_red."
                ))
            }),
    });
    let color = color.transpose()?;
    let display = input.display.as_ref();
    let display = display
        .map(|text| clean(text, "display", LETTERS))
        .transpose()?;
    let prefix = beside(input.prefix.as_ref(), "prefix")?;
    let suffix = beside(input.suffix.as_ref(), "suffix")?;
    Ok(Plan {
        about,
        name,
        is_new,
        holders,
        display,
        prefix,
        suffix,
        color,
        known,
    })
}

fn slot_of(slot: &Slot) -> Option<DisplaySlot> {
    match slot {
        Slot::Sidebar => Some(DisplaySlot::Sidebar),
        Slot::List => Some(DisplaySlot::List),
        Slot::BelowName => Some(DisplaySlot::BelowName),
        Slot::None | Slot::Other(_) => None,
    }
}

/// The slots an objective stands in.
fn slots(name: &str) -> SdkResult<Vec<DisplaySlot>> {
    Ok(match objective(name)? {
        Some(objective) => objective.state()?.slots,
        None => Vec::new(),
    })
}

fn before(input: &Input, plan: &Plan) -> SdkResult<Before> {
    let mut before = Before::default();
    let name = &plan.name;
    match input.action {
        Action::SetScore | Action::ResetScore => before.scores(name, &plan.holders)?,
        Action::SetObjective => {
            before.goal(name, false)?;
            match input.slot.as_ref().map(slot_of) {
                Some(Some(slot)) => before.slot(slot)?,
                Some(None) => {
                    for slot in slots(name)? {
                        before.slot(slot)?;
                    }
                }
                None => {}
            }
        }
        Action::RemoveObjective => before.goal(name, true)?,
        Action::SetTeam => before.team(name, false)?,
        Action::RemoveTeam => before.team(name, true)?,
        Action::JoinTeam | Action::LeaveTeam | Action::Other(_) => before.members(&plan.holders)?,
    }
    Ok(before)
}

fn change(input: &Input, plan: &Plan) -> SdkResult<()> {
    let (objective, team) = (Objective::of(&plan.name), Team::of(&plan.name));
    match input.action {
        Action::SetScore => {
            for holder in &plan.holders {
                objective.set_score(holder, input.score.unwrap_or_default())?;
            }
        }
        Action::ResetScore => {
            for holder in &plan.holders {
                objective.reset_score(holder)?;
            }
        }
        Action::SetObjective => {
            let text = plan.display.as_ref().map(|text| Text::plain(text.as_str()));
            if plan.is_new {
                let criterion = input.criterion.as_deref().unwrap_or("dummy");
                let text = text.unwrap_or_else(|| Text::plain(plan.name.as_str()));
                Objective::add(&plan.name, criterion.trim(), text)?;
            } else if let Some(text) = text {
                let render: RenderType = objective.state()?.render_type;
                objective.set_display(text, render)?;
            }
            match input.slot.as_ref().map(slot_of) {
                Some(Some(slot)) => objective.display_in(slot)?,
                Some(None) => {
                    for slot in slots(&plan.name)? {
                        Objective::clear_slot(slot)?;
                    }
                }
                None => {}
            }
        }
        Action::RemoveObjective => objective.remove()?,
        Action::SetTeam => {
            if plan.is_new {
                Team::add(&plan.name)?;
            }
            if let Some(text) = &plan.display {
                team.set_display(&Text::plain(text.as_str()))?;
            }
            if let Some(text) = &plan.prefix {
                team.set_prefix(&Text::plain(text.as_str()))?;
            }
            if let Some(text) = &plan.suffix {
                team.set_suffix(&Text::plain(text.as_str()))?;
            }
            if let Some(color) = &plan.color {
                team.set_color(TeamColor::of(color))?;
            }
            if let Some(is_on) = input.friendly_fire {
                team.set_friendly_fire(is_on)?;
            }
        }
        Action::RemoveTeam => team.remove()?,
        Action::JoinTeam => {
            for holder in &plan.holders {
                team.join(holder)?;
            }
        }
        Action::LeaveTeam | Action::Other(_) => {
            for holder in &plan.holders {
                // Whoever is in none stays so.
                if Team::of_holder(holder)?.is_some() {
                    Team::leave(holder)?;
                }
            }
        }
    }
    Ok(())
}

impl Own for Change {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Gives scores, makes objectives and shows them in the sidebar of the scoreboard, makes \
            teams with a color and a prefix, and puts players into them.";
        Tool::change("scoreboard.change", text)
            .title("Set scores and teams")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(input)?;
        let mut asked = Question::from(format!("On the scoreboard: {}.", plan.about));
        let words = [&plan.display, &plan.prefix, &plan.suffix];
        let words: Vec<_> = words
            .into_iter()
            .flatten()
            .map(|text| text.trim())
            .collect();
        if !words.is_empty() {
            asked = asked.with_words(&words.join(" | "));
        }
        question(call, ids(&plan.known), asked)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(&input)?;
        let before = before(&input, &plan).map_err(failed)?;
        let kept = undo::scoreboard(call, plan.about.clone(), &before)?;
        if let Err(why) = change(&input, &plan) {
            // A part of it may have happened.
            let is_same = before.now().is_ok_and(|now| now == before);
            if is_same {
                return Err(failed(why));
            }
            let number = kept.has_happened();
            return Err(Stop::Failed(format!(
                "It broke off: {why}. undo.run {number} takes back what was done."
            )));
        }
        let has_lines = matches!(input.action, Action::SetScore | Action::JoinTeam);
        let mut no_players = plan.holders;
        no_players.retain(|holder| has_lines && here(holder).is_none());
        let answer = Answer {
            done: plan.about,
            no_players,
            undo: Some(kept.has_happened()),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(action: Action) -> Input {
        Input {
            action,
            objective: None,
            team: None,
            players: None,
            score: None,
            display: None,
            criterion: None,
            slot: None,
            color: None,
            prefix: None,
            suffix: None,
            friendly_fire: None,
        }
    }

    #[test]
    fn an_action_takes_only_what_it_uses() {
        let mut score = input(Action::SetScore);
        score.objective = Some("kills".to_owned());
        assert!(only_its_own(&score).is_ok());
        score.team = Some("red".to_owned());
        let Err(Stop::Refused(why)) = only_its_own(&score) else {
            panic!("it is taken");
        };
        assert!(why.contains("set-score has no team"), "{why}");
        assert!(only_its_own(&input(Action::Other("x".to_owned()))).is_err());
    }

    #[test]
    fn a_name_is_one_word() {
        let of = |text: &str| name(Some(&text.to_owned()), "team").is_ok();
        assert_eq!(
            ["red", " red ", "", "a b", "@a", "§cred", "*"].map(of),
            [true, true, false, false, false, false, false]
        );
        assert!(name(None, "team").is_err());
    }

    #[test]
    fn a_prefix_keeps_its_blank() {
        let of = |text: &str| beside(Some(&text.to_owned()), "prefix").unwrap_or_default();
        assert_eq!(of("[Red] ").as_deref(), Some("[Red] "));
        assert_eq!(of("").as_deref(), Some(""));
    }
}
