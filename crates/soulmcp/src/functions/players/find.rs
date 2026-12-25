use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::access::is_online;
use super::get::seen;
use super::who;

record! {
    /// Whom to look for.
    pub struct Input {
        /// A part of the name; without it all.
        text: String = String::new(),
        /// How many, up to 100.
        limit: u32 = 20,
    }
}

record! {
    /// Somebody who has been here.
    pub struct One {
        /// Their name.
        name: String,
        /// Their id.
        uuid: String,
        /// Whether they are in the game now.
        online: bool = false,
        /// When they were last here, if the server still knows it: the day, or the time if your key
        /// sees private data. players.get always knows it.
        last_seen: Option<String>,
    }
}

record! {
    /// Who was found.
    pub struct Answer {
        /// How many there are in all.
        total: u32,
        /// The best first, and then who was here last.
        players: Vec<One>,
    }
}

pub struct Find;

impl Own for Find {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Finds players who have been here by a part of their name, whether they are online \
            or not. players.get tells more of one.";
        Tool::read("players.find", text).title("Find players")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let found = who::matching(input.text.trim())?;
        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let found = found.into_iter().take(input.limit.clamp(1, 100) as usize);
        let players = found.map(|(who, last)| {
            let online = is_online(who.id);
            One {
                uuid: soulkit::uuid::write(who.id.to_u128()),
                name: who.name,
                online,
                last_seen: (!online).then(|| seen(call, last)).flatten(),
            }
        });
        let players = players.collect();
        Ok(Answer { total, players }.into())
    }
}
