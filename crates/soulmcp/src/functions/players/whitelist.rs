use std::collections::HashMap;
use std::fmt::Write as _;

use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulkit_server::sdk::OfflinePlayer;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::undo::again;
use super::super::{Own, Reply};
use super::access;
use super::who::{self, Known, ids, listed, names};

words! {
    /// What to do with the whitelist.
    pub enum Action {
        /// Says who is on it, and whether it is on.
        List = "list",
        /// Lets players in.
        Add = "add",
        /// Takes players off.
        Remove = "remove",
        /// From now on only those on the list may join, and operators.
        On = "on",
        /// Anybody may join. A person has to agree.
        Off = "off",
    }
}

record! {
    /// What to do.
    pub struct Input {
        /// What to do.
        action: Action = Action::List,
        /// For `add` and `remove`: names or UUIDs. They need not have been here.
        players: Vec<String> = Vec::new(),
        /// For `list`: how many, up to 500.
        limit: u32 = 200,
        /// For `list`: only names behind this one in the alphabet, `next` of the answer before.
        after: Option<String>,
    }
}

record! {
    /// The whitelist as it is now.
    pub struct Answer {
        /// Whether it is on: only those on it and operators may join.
        on: bool,
        /// How many are on it.
        total: u32,
        /// For `list`: who is on it, by name.
        players: Vec<String> = Vec::new(),
        /// If there are more: what to give as `after` for them.
        next: Option<String>,
        /// Whom or what this call has changed.
        changed: Vec<String> = Vec::new(),
        /// What was so before; nothing has changed there.
        already: Vec<String> = Vec::new(),
        /// Those added who have never been here: look whether the name is right.
        never_here: Vec<String> = Vec::new(),
        /// Players who had to leave, since the server sends away who is not on the list.
        sent_away: Vec<String> = Vec::new(),
        /// The number with which undo.run takes it back.
        undo: Option<u64>,
    }
}

pub struct Whitelist;

/// Those on the list by name.
fn on_it() -> Result<Vec<Known>, Stop> {
    let mut names: HashMap<u128, String> = HashMap::new();
    for (player, name) in OfflinePlayer::all().map_err(super::super::tick::failed)? {
        if !name.is_empty() {
            names.insert(player.uuid.to_u128(), name);
        }
    }
    let ids = access::whitelisted()?.into_iter();
    let known = ids.map(|id| match names.remove(&id.to_u128()) {
        Some(name) => Known { id, name },
        None => Known::of(id),
    });
    let mut known: Vec<_> = known.collect();
    known.sort_by_key(|who| order(&who.name));
    Ok(known)
}

fn order(name: &str) -> (String, String) {
    (name.to_lowercase(), name.to_owned())
}

fn is_on_it(all: &[Known], who: &Known) -> bool {
    all.iter().any(|one| one.id.to_u128() == who.id.to_u128())
}

/// What is to be done, if there is something.
#[derive(Default)]
struct Plan {
    /// Whom it concerns.
    players: Vec<Known>,
    /// The new state of the switch.
    switch: Option<bool>,
    already: Vec<String>,
    /// Who has to leave.
    leaving: Vec<Known>,
}

fn plan(input: &Input) -> Result<Plan, Stop> {
    let mut plan = Plan::default();
    let is_about_players = matches!(input.action, Action::Add | Action::Remove);
    if is_about_players == input.players.is_empty() {
        return Err(Stop::refused(if is_about_players {
            "players is empty: name at least one."
        } else {
            "players is only for add and remove."
        }));
    }
    let (all, is_on) = (on_it()?, access::is_whitelist_on()?);
    match &input.action {
        Action::List | Action::Other(_) => {}
        Action::Add => {
            let given = who::all(&input.players)?;
            let (old, new): (Vec<_>, Vec<_>) =
                given.into_iter().partition(|who| is_on_it(&all, who));
            (plan.already, plan.players) = (names(&old), new);
        }
        Action::Remove => {
            for text in &input.players {
                let text = text.trim();
                let here = who::here(text);
                let found = all.iter().find(|one| {
                    let is_it = |who: &Known| who.id.to_u128() == one.id.to_u128();
                    one.name.eq_ignore_ascii_case(text)
                        || soulkit::uuid::read(text) == Some(one.id.to_u128())
                        || here.as_ref().is_some_and(is_it)
                });
                match found {
                    Some(who) if !is_on_it(&plan.players, who) => plan.players.push(who.clone()),
                    Some(_) => {}
                    None => plan.already.push(text.to_owned()),
                }
            }
            if is_on {
                let left = all.iter().filter(|who| !is_on_it(&plan.players, who));
                let left: Vec<_> = left.map(|who| who.id).collect();
                plan.leaving = access::unlisted(&left)?;
            }
        }
        Action::On | Action::Off => {
            let on = input.action == Action::On;
            if on == is_on {
                plan.already.push(input.action.word().to_owned());
            } else {
                plan.switch = Some(on);
                if on {
                    let listed: Vec<_> = all.iter().map(|who| who.id).collect();
                    plan.leaving = access::unlisted(&listed)?;
                }
            }
        }
    }
    Ok(plan)
}

impl Plan {
    /// What will be different.
    fn about(&self, action: &Action) -> Option<String> {
        let names = listed(&names(&self.players));
        match (action, self.switch) {
            (_, Some(true)) => {
                Some("The whitelist on: only those on it and operators may join".to_owned())
            }
            (_, Some(false)) => Some("The whitelist off: everybody may join".to_owned()),
            (Action::Add, None) if !self.players.is_empty() => {
                Some(format!("On the whitelist: {names}"))
            }
            (Action::Remove, None) if !self.players.is_empty() => {
                Some(format!("Off the whitelist: {names}"))
            }
            _ => None,
        }
    }
}

impl Own for Whitelist {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The whitelist, the list of players who are allowed to join: says who is on it and \
            whether it is on, adds players and removes them, and switches it on or off.";
        Tool::change("players.whitelist", text)
            .title("Whitelist")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(input)?;
        let Some(mut text) = plan.about(&input.action) else {
            return Ok(None);
        };
        if !plan.leaving.is_empty() {
            let leaving = listed(&names(&plan.leaving));
            let _ = write!(text, ". Has to leave the game now: {leaving}");
        }
        text.push('.');
        if plan.switch == Some(false) {
            return Err(Stop::Ask(text.into()));
        }
        let mut whom = ids(&plan.players);
        whom.extend(ids(&plan.leaving));
        whom.sort();
        whom.dedup();
        who::question(call, whom, text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(&input)?;
        let mut answer = Answer {
            on: false,
            total: 0,
            players: Vec::new(),
            next: None,
            changed: Vec::new(),
            already: plan.already.clone(),
            never_here: Vec::new(),
            sent_away: Vec::new(),
            undo: None,
        };
        if let Some(about) = plan.about(&input.action) {
            let action = match (&input.action, plan.switch) {
                (_, Some(true)) => Action::Off,
                (_, Some(false)) => Action::On,
                (Action::Add, None) => Action::Remove,
                (_, None) => Action::Add,
            };
            let back = Input {
                action,
                players: ids(&plan.players),
                limit: 1,
                after: None,
            };
            let kept = call.can_undo(New {
                about,
                how: again("players.whitelist", back),
                kept_bytes: None,
            })?;
            let mut work = || -> Result<(), Stop> {
                if let Some(on) = plan.switch {
                    access::switch_whitelist(on)?;
                    answer.changed.push(input.action.word().to_owned());
                }
                for who in &plan.players {
                    access::whitelist(who, input.action == Action::Add)?;
                    answer.changed.push(who.name.clone());
                }
                Ok(())
            };
            let done = work();
            let has_begun = !answer.changed.is_empty();
            answer.undo = Some(super::part(done, has_begun, kept, &answer.changed)?);
            answer.sent_away = names(&plan.leaving);
            if input.action == Action::Add {
                let never = plan.players.iter().filter(|who| {
                    let has_played = OfflinePlayer::of(who.id).has_played();
                    !has_played.unwrap_or(true) && !access::is_online(who.id)
                });
                answer.never_here = never.map(|who| who.name.clone()).collect();
            }
        }
        let mut all = names(&on_it()?);
        answer.on = access::is_whitelist_on()?;
        answer.total = u32::try_from(all.len()).unwrap_or(u32::MAX);
        if input.action == Action::List {
            if let Some(after) = &input.after {
                all.retain(|name| order(name) > order(after));
            }
            let limit = input.limit.clamp(1, 500) as usize;
            let is_more = all.len() > limit;
            all.truncate(limit);
            answer.next = all.last().filter(|_| is_more).cloned();
            answer.players = all;
        }
        Ok(answer.into())
    }
}
