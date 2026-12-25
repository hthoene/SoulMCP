use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::Hide;
use soulmcp_core::players::{Ban, Banned};
use soulmcp_core::time;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::access;

record! {
    /// Which bans.
    pub struct Input {
        /// Only those with this text in the name, the reason or whoever has banned them.
        text: Option<String>,
        /// How many, up to 100.
        limit: u32 = 50,
        /// How many to pass over: `next` of the answer before.
        after: u32 = 0,
    }
}

record! {
    /// A ban.
    pub struct One {
        /// The player.
        name: Option<String>,
        /// Their id.
        uuid: Option<String>,
        /// The address, if it is not a player who is banned. Without the right to see private data
        /// it is only a number.
        address: Option<String>,
        /// Since when.
        since: Option<String>,
        /// Who has banned them. `Server` are plugins, and so are you.
        by: String,
        /// Why.
        reason: Option<String>,
        /// Until when; missing for ever.
        until: Option<String>,
    }
}

record! {
    /// Who is banned.
    pub struct Answer {
        /// How many there are in all.
        total: u32,
        /// The newest first.
        bans: Vec<One>,
        /// If there are more: what to give as `after` for them.
        next: Option<u32>,
    }
}

pub struct Bans;

/// A ban as an agent may see it.
pub fn one(ban: Ban, hide: &mut Hide) -> One {
    let (name, uuid, address) = match ban.who {
        Banned::Player { id, name } => {
            let name = Some(name).filter(|name| !name.is_empty());
            (name, Some(soulkit::uuid::write(id)), None)
        }
        Banned::Address(address) => (None, None, Some(hide.text(&address))),
    };
    One {
        name,
        uuid,
        address,
        since: ban.since.map(time::text),
        by: hide.text(&ban.by),
        reason: ban.reason.map(|reason| hide.text(&reason)),
        until: ban.until,
    }
}

impl Own for Bans {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Who is banned, players and addresses: since when, by whom and why. Addresses are \
            numbers unless your key sees private data.";
        Tool::read("players.bans", text).title("Banned players")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let mut bans = access::bans()?;
        bans.sort_by_key(|ban| std::cmp::Reverse(ban.since));
        let mut hide = Hide::new(call.view.rights.sees_private());
        let mut bans: Vec<_> = bans.into_iter().map(|ban| one(ban, &mut hide)).collect();
        // Only what is shown is searched, so that no address can be guessed.
        if let Some(part) = input.text.map(|text| text.to_lowercase()) {
            bans.retain(|ban| {
                let texts = [&ban.name, &ban.address, &ban.reason, &Some(ban.by.clone())];
                let has = |text: &String| text.to_lowercase().contains(&part);
                texts.into_iter().flatten().any(has)
            });
        }
        let total = u32::try_from(bans.len()).unwrap_or(u32::MAX);
        let limit = input.limit.clamp(1, 100);
        let end = input.after.saturating_add(limit);
        let page = bans.into_iter().skip(input.after as usize);
        let answer = Answer {
            total,
            bans: page.take(limit as usize).collect(),
            next: (end < total).then_some(end),
        };
        Ok(answer.into())
    }
}
