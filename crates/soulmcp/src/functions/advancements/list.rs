use std::collections::BTreeSet;

use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::plain;
use super::super::strangers::Quote;
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::{Advancement, all, obtained, who};

words! {
    /// Which ones.
    pub enum Only {
        /// Those the player has.
        Done = "done",
        /// Those that are missing.
        Missing = "missing",
        /// Both.
        All = "all",
    }
}

record! {
    /// Of which player, and which ones.
    pub struct Input {
        /// The name or UUID of a player in the game. Without it: what there is.
        player: Option<String>,
        /// Which ones of the player.
        only: Only = Only::All,
        /// A part of the id, such as `end/`, or of the title and what has to be done, in English.
        search: Option<String>,
        /// Also those players do not see, which only give recipes or work for a data pack.
        hidden: bool = false,
        /// How many, up to 200.
        limit: u32 = 50,
    }
}

record! {
    /// An advancement.
    pub struct Row {
        /// Its id, for advancements.grant. Those of the game are named after what has to be done.
        id: String,
        /// Its title and what has to be done, as the game has them in English.
        title: Option<String>,
        /// The same if a data pack has written it.
        text: Option<Quote>,
        /// Whether the player has it.
        done: Option<bool>,
        /// If it is begun: how many of its criteria the player has, of how many.
        progress: Option<String>,
    }
}

record! {
    /// The advancements.
    pub struct Answer {
        /// The player.
        player: Option<String>,
        /// How many of those that fit the player has.
        done: Option<u32>,
        /// How many fit.
        of: u32,
        /// Some of them, by their ids.
        advancements: Vec<Row>,
        /// How many more there are than told.
        left_out: u32,
    }
}

pub struct List;

fn row(call: &Call<'_>, one: &Advancement, has: Option<&BTreeSet<String>>) -> Row {
    let is_done = has.map(|has| one.is_done(has));
    let count = has.map_or(0, BTreeSet::len);
    let is_begun = is_done == Some(false) && count > 0;
    let progress = is_begun.then(|| format!("{count}/{}", one.criteria.len()));
    let text = one.text.as_deref();
    Row {
        id: plain(&one.id),
        title: one.title.clone(),
        text: text.map(|text| Quote::new(call, "text of an advancement", text)),
        done: is_done,
        progress,
    }
}

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Advancements: which ones a player has made, and which are missing.";
        Tool::read("advancements.list", text).title("Advancements")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let who = input.player.as_deref().map(who).transpose()?;
        let of_player = match &who {
            Some(who) => Some(obtained(call, who.id)?),
            None if input.only != Only::All => {
                return Err(Stop::refused("only needs a player."));
            }
            None => None,
        };
        let part = input.search.map(|part| part.trim().to_lowercase());
        let mut found = all().map_err(failed)?;
        found.retain(|one| {
            let texts = [&one.title, &one.text].into_iter().flatten();
            let texts: Vec<_> = texts.map(|text| text.to_lowercase()).collect();
            let in_text = |part: &String| texts.iter().any(|text| text.contains(part));
            let fits = |part: &String| one.id.contains(part.as_str()) || in_text(part);
            (input.hidden || one.is_shown) && part.as_ref().is_none_or(fits)
        });
        found.sort_by(|one, other| one.id.cmp(&other.id));
        let of = found.len();
        let nothing = BTreeSet::new();
        let has = |one: &Advancement| {
            let of_player = of_player.as_ref()?;
            Some(of_player.get(&one.id).unwrap_or(&nothing))
        };
        let is_done = |one: &Advancement| has(one).is_some_and(|has| one.is_done(has));
        let done = found.iter().filter(|one| is_done(one)).count();
        match input.only {
            Only::Done => found.retain(is_done),
            Only::Missing => found.retain(|one| !is_done(one)),
            Only::All | Only::Other(_) => {}
        }
        let limit = input.limit.clamp(1, 200) as usize;
        let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        let left_out = count(found.len().saturating_sub(limit));
        let rows = found
            .into_iter()
            .take(limit)
            .map(|one| row(call, &one, has(&one)));
        let answer = Answer {
            advancements: rows.collect(),
            done: who.is_some().then(|| count(done)),
            player: who.map(|who| who.name),
            of: count(of),
            left_out,
        };
        Ok(answer.into())
    }
}
