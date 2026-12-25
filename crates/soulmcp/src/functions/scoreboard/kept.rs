//! What a part of the scoreboard was like, to put it back.

use serde::{Deserialize, Serialize};
use soulkit_server::sdk::scoreboard::{
    CollisionRule, DisplaySlot, NumberFormat, Objective, RenderType, Team, TeamColor, Visibility,
};
use soulkit_server::sdk::{Result as SdkResult, Text};
use soulmcp_core::told::Stop;

use super::super::tick::failed;

/// Scores that follow the player and cannot be set.
const BY_ITSELF: [&str; 6] = ["air", "armor", "food", "health", "level", "xp"];

/// How numbers show.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
enum Numbers {
    Usual,
    Blank,
    Styled(String),
    Fixed(String),
}

impl From<&NumberFormat> for Numbers {
    fn from(format: &NumberFormat) -> Self {
        match format {
            NumberFormat::Blank => Self::Blank,
            NumberFormat::Styled(text) => Self::Styled(text.as_str().to_owned()),
            NumberFormat::Fixed(text) => Self::Fixed(text.as_str().to_owned()),
            NumberFormat::Default => Self::Usual,
        }
    }
}

impl Numbers {
    fn format(&self) -> NumberFormat {
        match self {
            Self::Usual => NumberFormat::Default,
            Self::Blank => NumberFormat::Blank,
            Self::Styled(text) => NumberFormat::Styled(Text::json(text.as_str())),
            Self::Fixed(text) => NumberFormat::Fixed(Text::json(text.as_str())),
        }
    }
}

/// One score.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
struct Score {
    value: i32,
    is_locked: bool,
    display: Option<String>,
    numbers: Numbers,
}

/// An objective, with its scores if it goes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
struct Goal {
    criterion: String,
    display: String,
    is_hearts: bool,
    numbers: Numbers,
    scores: Option<Vec<(String, Score)>>,
}

/// A team, with its members if it goes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "they are the options of the game"
)]
struct Crew {
    display: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    color: Option<String>,
    is_friendly_fire: bool,
    sees_invisible: bool,
    tags: String,
    deaths: String,
    pushes: String,
    members: Option<Vec<String>>,
}

/// Parts of the scoreboard as they are before a change; `None` is what was not there.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Before {
    goals: Vec<(String, Option<Goal>)>,
    slots: Vec<(u32, Option<String>)>,
    scores: Vec<(String, String, Option<Score>)>,
    teams: Vec<(String, Option<Crew>)>,
    members: Vec<(String, Option<String>)>,
}

/// An objective of this name, if there is one.
pub fn objective(name: &str) -> SdkResult<Option<Objective>> {
    let mut all = Objective::all()?.into_iter();
    Ok(all.find(|one| one.name() == name))
}

/// A team of this name, if there is one.
pub fn team(name: &str) -> SdkResult<Option<Team>> {
    let mut all = Team::all()?.into_iter();
    Ok(all.find(|one| one.name() == name))
}

fn scores(objective: &Objective) -> SdkResult<Vec<(String, Score)>> {
    let scores = objective.scores()?.into_iter().map(|one| {
        let score = Score {
            value: one.value,
            is_locked: one.locked,
            display: one.display.map(|text| text.as_str().to_owned()),
            numbers: (&one.number_format).into(),
        };
        (one.holder, score)
    });
    Ok(scores.collect())
}

fn put(objective: &Objective, holder: &str, score: &Score) -> SdkResult<()> {
    objective.set_score(holder, score.value)?;
    objective.set_score_locked(holder, score.is_locked)?;
    let display = score.display.as_deref().map(Text::json);
    objective.set_score_display(holder, display.as_ref())?;
    objective.set_score_format(holder, &score.numbers.format())
}

fn visibility(name: &str) -> Visibility {
    let all = [
        Visibility::Always,
        Visibility::Never,
        Visibility::HideForOtherTeams,
        Visibility::HideForOwnTeam,
    ];
    let mut all = all.into_iter();
    all.find(|one| one.name() == name)
        .unwrap_or(Visibility::Always)
}

fn pushes(name: &str) -> CollisionRule {
    let all = [
        CollisionRule::Always,
        CollisionRule::Never,
        CollisionRule::PushOtherTeams,
        CollisionRule::PushOwnTeam,
    ];
    let mut all = all.into_iter();
    all.find(|one| one.name() == name)
        .unwrap_or(CollisionRule::Always)
}

impl Goal {
    fn of(objective: &Objective, with_scores: bool) -> SdkResult<Self> {
        let state = objective.state()?;
        Ok(Self {
            criterion: state.criterion,
            display: state.display.as_str().to_owned(),
            is_hearts: state.render_type == RenderType::Hearts,
            numbers: (&state.number_format).into(),
            scores: with_scores.then(|| scores(objective)).transpose()?,
        })
    }

    fn put(&self, objective: &Objective) -> SdkResult<()> {
        let render = if self.is_hearts {
            RenderType::Hearts
        } else {
            RenderType::Integer
        };
        objective.set_display(Text::json(self.display.as_str()), render)?;
        objective.set_number_format(&self.numbers.format())
    }
}

impl Crew {
    fn of(team: &Team, with_members: bool) -> SdkResult<Self> {
        let options = team.options()?;
        let text = |text: Option<Text>| text.map(|text| text.as_str().to_owned());
        Ok(Self {
            display: text(options.display),
            prefix: text(options.prefix),
            suffix: text(options.suffix),
            color: options.color.map(|color| color.name().to_owned()),
            is_friendly_fire: options.friendly_fire,
            sees_invisible: options.see_friendly_invisibles,
            tags: options.nametag_visibility.name().to_owned(),
            deaths: options.death_message_visibility.name().to_owned(),
            pushes: options.collision_rule.name().to_owned(),
            members: with_members.then(|| team.members()).transpose()?,
        })
    }

    fn put(&self, team: &Team) -> SdkResult<()> {
        let text = |text: &Option<String>| match text {
            Some(text) => Text::json(text.as_str()),
            None => Text::plain(""),
        };
        team.set_display(&text(&self.display))?;
        team.set_prefix(&text(&self.prefix))?;
        team.set_suffix(&text(&self.suffix))?;
        team.set_color(self.color.as_deref().and_then(TeamColor::of))?;
        team.set_friendly_fire(self.is_friendly_fire)?;
        team.set_see_friendly_invisibles(self.sees_invisible)?;
        team.set_nametag_visibility(visibility(&self.tags))?;
        team.set_death_message_visibility(visibility(&self.deaths))?;
        team.set_collision_rule(pushes(&self.pushes))
    }
}

impl Before {
    /// Remembers an objective; one that `goes` with its scores and the slots that show it.
    pub fn goal(&mut self, name: &str, goes: bool) -> SdkResult<()> {
        let found = objective(name)?;
        let goal = found.as_ref().map(|one| Goal::of(one, goes)).transpose()?;
        if let (Some(found), true) = (&found, goes) {
            for slot in found.state()?.slots {
                self.slot(slot)?;
            }
        }
        self.goals.push((name.to_owned(), goal));
        Ok(())
    }

    /// Remembers what a slot shows.
    pub fn slot(&mut self, slot: DisplaySlot) -> SdkResult<()> {
        let raw = slot.to_raw();
        if !self.slots.iter().any(|(known, _)| *known == raw) {
            let shown = Objective::in_slot(slot)?;
            self.slots
                .push((raw, shown.map(|one| one.name().to_owned())));
        }
        Ok(())
    }

    /// Remembers the scores of these in an objective.
    pub fn scores(&mut self, of: &str, holders: &[String]) -> SdkResult<()> {
        let mut known: std::collections::HashMap<_, _> = match objective(of)? {
            Some(objective) => scores(&objective)?.into_iter().collect(),
            None => std::collections::HashMap::new(),
        };
        let one = |holder: &String| (of.to_owned(), holder.clone(), known.remove(holder));
        self.scores.extend(holders.iter().map(one));
        Ok(())
    }

    /// Remembers a team; one that `goes` with its members.
    pub fn team(&mut self, name: &str, goes: bool) -> SdkResult<()> {
        let crew = team(name)?;
        let crew = crew.map(|one| Crew::of(&one, goes)).transpose()?;
        self.teams.push((name.to_owned(), crew));
        Ok(())
    }

    /// Remembers in which team these are.
    pub fn members(&mut self, holders: &[String]) -> SdkResult<()> {
        for holder in holders {
            let team = Team::of_holder(holder)?;
            self.members
                .push((holder.clone(), team.map(|team| team.name().to_owned())));
        }
        Ok(())
    }

    /// The same parts as they are now, and refuses what cannot be put back.
    pub fn now(&self) -> Result<Self, Stop> {
        let mut now = Self::default();
        for (name, before) in &self.goals {
            let is_there = objective(name).map_err(failed)?.is_some();
            fits(
                name,
                before.as_ref().map(|goal| goal.scores.is_some()),
                is_there,
            )?;
            now.goal(name, before.is_none()).map_err(failed)?;
        }
        for (name, before) in &self.teams {
            let is_there = team(name).map_err(failed)?.is_some();
            fits(
                name,
                before.as_ref().map(|crew| crew.members.is_some()),
                is_there,
            )?;
            now.team(name, before.is_none()).map_err(failed)?;
        }
        for slot in self
            .slots
            .iter()
            .filter_map(|(raw, _)| DisplaySlot::from_raw(*raw))
        {
            now.slot(slot).map_err(failed)?;
        }
        // They are all of one objective.
        if let Some((of, ..)) = self.scores.first() {
            if objective(of).map_err(failed)?.is_none() {
                return Err(Stop::Refused(format!("The objective {of} is gone.")));
            }
            let holders = self.scores.iter().map(|(_, holder, _)| holder.clone());
            let holders: Vec<_> = holders.collect();
            now.scores(of, &holders).map_err(failed)?;
        }
        let holders: Vec<_> = self
            .members
            .iter()
            .map(|(holder, _)| holder.clone())
            .collect();
        now.members(&holders).map_err(failed)?;
        Ok(now)
    }

    /// Puts all of it back. Answers what could not come back.
    pub fn put(&self) -> SdkResult<Vec<String>> {
        let mut left = Vec::new();
        for (name, goal) in &self.goals {
            let Some(goal) = goal else {
                Objective::of(name).remove()?;
                continue;
            };
            if goal.scores.is_some() {
                Objective::add(name, &goal.criterion, Text::json(goal.display.as_str()))?;
            }
            goal.put(&Objective::of(name))?;
            // What follows the players comes back by itself.
            if BY_ITSELF.contains(&goal.criterion.as_str()) {
                continue;
            }
            for (holder, score) in goal.scores.iter().flatten() {
                put(&Objective::of(name), holder, score)?;
            }
        }
        for (raw, shown) in &self.slots {
            let Some(slot) = DisplaySlot::from_raw(*raw) else {
                continue;
            };
            match shown {
                Some(name) if objective(name)?.is_some() => {
                    Objective::of(name).display_in(slot)?;
                }
                Some(name) => left.push(format!("{name}, which is gone")),
                None => Objective::clear_slot(slot)?,
            }
        }
        for (of, holder, score) in &self.scores {
            match score {
                Some(score) => put(&Objective::of(of), holder, score)?,
                None => Objective::of(of).reset_score(holder)?,
            }
        }
        for (name, crew) in &self.teams {
            let Some(crew) = crew else {
                Team::of(name).remove()?;
                continue;
            };
            if crew.members.is_some() {
                Team::add(name)?;
            }
            crew.put(&Team::of(name))?;
            for holder in crew.members.iter().flatten() {
                // Whoever has joined another one since stays there.
                if Team::of_holder(holder)?.is_none() {
                    Team::of(name).join(holder)?;
                } else {
                    left.push(format!("{holder}, who is in another team by now"));
                }
            }
        }
        for (holder, before) in &self.members {
            match before {
                Some(name) if team(name)?.is_some() => Team::of(name).join(holder)?,
                Some(name) => left.push(format!("{holder}, whose team {name} is gone")),
                None if Team::of_holder(holder)?.is_some() => Team::leave(holder)?,
                None => {}
            }
        }
        Ok(left)
    }
}

/// Whether something can be put back: one that `went` must not have come again, one that was only
/// changed or made must still be there.
fn fits(name: &str, went: Option<bool>, is_there: bool) -> Result<(), Stop> {
    match (went == Some(true), is_there) {
        (true, true) => Err(Stop::Refused(format!(
            "There is a new {name} by now. Remove or keep that one first."
        ))),
        (false, false) => Err(Stop::Refused(format!("{name} is gone already."))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_is_read_again() {
        let score = Score {
            value: -7,
            is_locked: true,
            display: Some("\"Bob\"".to_owned()),
            numbers: Numbers::Fixed("\"many\"".to_owned()),
        };
        let goal = Goal {
            criterion: "dummy".to_owned(),
            display: "\"Kills\"".to_owned(),
            is_hearts: false,
            numbers: Numbers::Usual,
            scores: Some(vec![("Bob".to_owned(), score)]),
        };
        let before = Before {
            goals: vec![("kills".to_owned(), Some(goal)), ("new".to_owned(), None)],
            slots: vec![(1, Some("kills".to_owned()))],
            ..Before::default()
        };
        let text = serde_json::to_vec(&before).unwrap();
        assert_eq!(serde_json::from_slice::<Before>(&text).unwrap(), before);
    }

    #[test]
    fn nothing_new_is_overwritten() {
        // Removed, changed and made ones, each there and gone.
        for (went, is_there, fine) in [
            (Some(true), false, true),
            (Some(true), true, false),
            (Some(false), true, true),
            (Some(false), false, false),
            (None, true, true),
            (None, false, false),
        ] {
            assert_eq!(fits("kills", went, is_there).is_ok(), fine);
        }
    }

    #[test]
    fn the_rules_of_a_team_have_names() {
        assert_eq!(visibility("never"), Visibility::Never);
        assert_eq!(pushes("pushOwnTeam"), CollisionRule::PushOwnTeam);
    }
}
