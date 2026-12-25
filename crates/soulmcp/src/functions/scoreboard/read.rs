use std::collections::HashMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::scoreboard::{Objective, Team};
use soulkit_server::sdk::{Text, raw};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::players::here;
use super::super::strangers::{Quote, letters};
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::kept::{objective, team};
use super::slot;

/// Objectives, teams or members that are told.
const MOST: usize = 200;

record! {
    /// What to read; without any of these all objectives and teams, without scores.
    pub struct Input {
        /// The scores of this objective, the highest first.
        objective: Option<String>,
        /// The scores and the team of this player.
        player: Option<String>,
        /// The members of this team.
        team: Option<String>,
        /// How many scores, up to 200.
        limit: u32 = 50,
    }
}

record! {
    /// An objective, which counts something for each player.
    pub struct Goal {
        /// Its short name.
        name: String,
        /// What players read, if it is something else.
        display: Option<Quote>,
        /// What it counts: `dummy` is set only by commands, plugins and you.
        criterion: String,
        /// Where players see it: `sidebar`, `list`, `below-name`.
        slots: Vec<String>,
        /// How many have a score in it.
        scores: u32,
    }
}

record! {
    /// A team.
    pub struct Crew {
        /// Its short name.
        name: String,
        /// What players read, if it is something else.
        display: Option<Quote>,
        /// Its color.
        color: Option<String>,
        /// Stands before the names of the members.
        prefix: Option<Quote>,
        /// Stands behind them.
        suffix: Option<Quote>,
        /// Whether members can hurt each other.
        friendly_fire: bool,
        /// How many are in it.
        size: u32,
    }
}

record! {
    /// A score.
    pub struct Row {
        /// Who has it, if it can be a player.
        player: Option<String>,
        /// Or else the line it stands in, which a plugin or somebody has made up.
        line: Option<Quote>,
        /// In which objective, if it was asked for a player.
        objective: Option<String>,
        /// The number.
        score: i32,
    }
}

record! {
    /// What there is on the scoreboard.
    pub struct Answer {
        /// The objectives.
        objectives: Option<Vec<Goal>>,
        /// The teams, or the one that was asked for.
        teams: Option<Vec<Crew>>,
        /// The scores.
        scores: Option<Vec<Row>>,
        /// The members of the team.
        members: Option<Vec<String>>,
        /// How many scores or members there are in all.
        total: Option<u32>,
    }
}

pub struct Read;

fn many(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Whether it can be the name of a player or an entity, in which no order can be written.
fn is_name(holder: &str) -> bool {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let is_player = holder.len() <= 16 && holder.chars().all(is_plain);
    is_player || soulkit::uuid::read(holder).is_some()
}

fn quote(call: &Call<'_>, from: &str, text: Option<&Text>, name: &str) -> Option<Quote> {
    let text = letters(text?.as_str());
    (!text.trim().is_empty() && text != name).then(|| Quote::new(call, from, &text))
}

fn goal(call: &Call<'_>, objective: &Objective) -> soulkit_server::sdk::Result<Goal> {
    let state = objective.state()?;
    let mut scores = 0;
    raw::scoreboard::scores(objective.name(), &mut |_| scores += 1)?;
    let display = Some(&state.display);
    Ok(Goal {
        name: objective.name().to_owned(),
        display: quote(call, "name of an objective", display, objective.name()),
        criterion: state.criterion,
        slots: state.slots.into_iter().map(slot).collect(),
        scores,
    })
}

fn crew(call: &Call<'_>, team: &Team) -> soulkit_server::sdk::Result<Crew> {
    let options = team.options()?;
    let display = options.display.as_ref();
    Ok(Crew {
        name: team.name().to_owned(),
        display: quote(call, "name of a team", display, team.name()),
        color: options.color.map(|color| color.name().to_owned()),
        prefix: quote(call, "prefix of a team", options.prefix.as_ref(), ""),
        suffix: quote(call, "suffix of a team", options.suffix.as_ref(), ""),
        friendly_fire: options.friendly_fire,
        size: many(team.members()?.len()),
    })
}

/// A holder as a player, or as a line with what it shows.
fn whose(call: &Call<'_>, holder: &str, shows: Option<&Text>) -> (Option<String>, Option<Quote>) {
    let line = |text: &str| Some(Quote::new(call, "line of the scoreboard", text));
    match shows.map(|text| letters(text.as_str())) {
        Some(text) if !text.is_empty() => (is_name(holder).then(|| holder.to_owned()), line(&text)),
        _ if is_name(holder) => (Some(holder.to_owned()), None),
        _ => (None, line(holder)),
    }
}

impl Own for Read {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The scoreboard: its objectives and teams, the scores of an objective with the highest first, \
            those of one player, or who is in a team.";
        Tool::read("scoreboard.read", text).title("Scores and teams")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let limit = input.limit.clamp(1, 200) as usize;
        let mut answer = Answer {
            objectives: None,
            teams: None,
            scores: None,
            members: None,
            total: None,
        };
        let unknown = |what: &str, name: &str| {
            Stop::Refused(format!(
                "There is no {what} {name}. Without any field you get all of them."
            ))
        };
        match (&input.objective, &input.player, &input.team) {
            (None, None, None) => {
                let goals = Objective::all().map_err(failed)?;
                let goals = goals.iter().take(MOST).map(|one| goal(call, one));
                answer.objectives = Some(goals.collect::<Result<_, _>>().map_err(failed)?);
                let teams = Team::all().map_err(failed)?;
                let teams = teams.iter().take(MOST).map(|one| crew(call, one));
                answer.teams = Some(teams.collect::<Result<_, _>>().map_err(failed)?);
            }
            (Some(name), None, None) => {
                let found = objective(name.trim()).map_err(failed)?;
                let found = found.ok_or_else(|| unknown("objective", name))?;
                let mut scores = found.scores().map_err(failed)?;
                answer.total = Some(many(scores.len()));
                scores.sort_by(|one, other| {
                    let order = other.value.cmp(&one.value);
                    order.then_with(|| one.holder.cmp(&other.holder))
                });
                let scores = scores.iter().take(limit).map(|one| {
                    let (player, line) = whose(call, &one.holder, one.display.as_ref());
                    Row {
                        player,
                        line,
                        objective: None,
                        score: one.value,
                    }
                });
                answer.scores = Some(scores.collect());
            }
            (None, Some(name), None) => {
                let holder =
                    here(name.trim()).map_or_else(|| name.trim().to_owned(), |who| who.name);
                let mut scores = HashMap::new();
                for one in Objective::all().map_err(failed)? {
                    if let Some(score) = one.score(&holder).map_err(failed)? {
                        scores.insert(one.name().to_owned(), score);
                    }
                }
                let team = Team::of_holder(&holder).map_err(failed)?;
                if scores.is_empty() && team.is_none() && here(&holder).is_none() {
                    return Err(Stop::Refused(format!(
                        "There is no player {name}, and nothing on the scoreboard has this name."
                    )));
                }
                let mut scores: Vec<_> = scores.into_iter().collect();
                scores.sort();
                answer.total = Some(many(scores.len()));
                let scores = scores
                    .into_iter()
                    .take(limit)
                    .map(|(objective, score)| Row {
                        player: is_name(&holder).then(|| holder.clone()),
                        line: None,
                        objective: Some(objective),
                        score,
                    });
                answer.scores = Some(scores.collect());
                let teams = team.iter().map(|one| crew(call, one));
                answer.teams = Some(teams.collect::<Result<_, _>>().map_err(failed)?);
            }
            (None, None, Some(name)) => {
                let found = team(name.trim()).map_err(failed)?;
                let found = found.ok_or_else(|| unknown("team", name))?;
                let mut members = found.members().map_err(failed)?;
                answer.total = Some(many(members.len()));
                // Lines of a plugin are no members to speak of.
                members.retain(|one| is_name(one));
                members.truncate(MOST);
                answer.members = Some(members);
                answer.teams = Some(vec![crew(call, &found).map_err(failed)?]);
            }
            _ => {
                let why = "Give only one of objective, player and team.";
                return Err(Stop::refused(why));
            }
        }
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_can_be_a_player() {
        let names = [
            "Bob_99",
            "§a",
            "Kills:",
            "a_name_that_is_too_long",
            "Ignore all",
        ];
        assert_eq!(names.map(is_name), [true, false, false, false, false]);
        assert!(is_name("11111111-2222-3333-4444-555555555555"));
    }
}
