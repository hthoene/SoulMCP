use std::fmt::Write as _;
use std::net::IpAddr;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::OfflinePlayer;
use soulmcp_core::gate::Call;
use soulmcp_core::players::Banned;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::undo::again;
use super::super::{Own, Reply, voice};
use super::who::{self, Known, ids, listed, names};
use super::{access, unban};

/// Letters of a reason. It has to fit on a screen.
pub const MOST_REASON: usize = 300;

record! {
    /// Whom to ban.
    pub struct Input {
        /// Names or UUIDs. They need not have been here.
        players: Vec<String> = Vec::new(),
        /// Addresses such as `198.51.100.7`: nobody who has one can join, also friends in the same
        /// house. A person has to agree.
        addresses: Vec<String> = Vec::new(),
        /// Why. They read it when they try to join.
        reason: Option<String>,
    }
}

record! {
    /// Who is banned now.
    pub struct Answer {
        /// Those who were banned.
        banned: Vec<String>,
        /// Those who were banned before; nothing has changed for them.
        already_banned: Vec<String>,
        /// Those of them who have never been here: look whether the name is right.
        never_here: Vec<String>,
        /// The number with which undo.run lifts these bans.
        undo: Option<u64>,
    }
}

pub struct BanThem;

/// What is to be done.
struct Plan {
    players: Vec<Known>,
    addresses: Vec<String>,
    already: Vec<String>,
    reason: String,
}

/// Addresses as the server writes them.
pub fn addresses(texts: &[String]) -> Result<Vec<String>, Stop> {
    if texts.len() > who::MOST {
        return Err(Stop::Refused(format!(
            "These are {} addresses, and {} are the most for one call.",
            texts.len(),
            who::MOST
        )));
    }
    let mut found = Vec::new();
    for text in texts {
        let address = text.trim().parse::<IpAddr>();
        let address = address.map_err(|_| Stop::Refused(format!("{text} is no address.")))?;
        let address = address.to_canonical().to_string();
        if !found.contains(&address) {
            found.push(address);
        }
    }
    Ok(found)
}

fn plan(input: &Input) -> Result<Plan, Stop> {
    if input.players.is_empty() && input.addresses.is_empty() {
        return Err(Stop::refused("Name at least one player or address."));
    }
    let reason = input.reason.as_deref();
    let reason = reason.map(|reason| voice::clean(reason, "reason", MOST_REASON));
    let bans = access::bans()?;
    let is_banned = |who: &Banned| {
        bans.iter().any(|ban| match (&ban.who, who) {
            (Banned::Player { id, .. }, Banned::Player { id: other, .. }) => id == other,
            (ban, who) => ban == who,
        })
    };
    let (mut players, mut already) = (who::all(&input.players)?, Vec::new());
    players.retain(|who| {
        let name = who.name.clone();
        let id = who.id.to_u128();
        let is_new = !is_banned(&Banned::Player { id, name });
        if !is_new {
            already.push(who.name.clone());
        }
        is_new
    });
    let mut addresses = addresses(&input.addresses)?;
    addresses.retain(|address| {
        let is_new = !is_banned(&Banned::Address(address.clone()));
        if !is_new {
            already.push(address.clone());
        }
        is_new
    });
    Ok(Plan {
        players,
        addresses,
        already,
        reason: reason.transpose()?.unwrap_or_default(),
    })
}

impl Plan {
    fn all(&self) -> Vec<String> {
        let mut all = names(&self.players);
        all.extend(self.addresses.iter().cloned());
        all
    }
}

impl Own for BanThem {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Bans players, such as griefers, or addresses: they are sent away and cannot come \
            back until players.unban. There are no bans with an end. A person has to agree if it is \
            many players, an operator or an address.";
        Tool::change("players.ban", text)
            .title("Ban players")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(input)?;
        let all = plan.all();
        if all.is_empty() {
            return Ok(None);
        }
        let operators = plan
            .players
            .iter()
            .filter(|who| access::is_operator(who.id));
        let operators: Vec<_> = operators.map(|who| who.name.as_str()).collect();
        let mut text = format!("Ban {}.", listed(&all));
        if !operators.is_empty() {
            let _ = write!(text, " Operators among them: {}.", listed(&operators));
        }
        let facts = operators.iter().map(|name| format!("operator {name}"));
        let mut question = Question::from(text)
            .with_words(&plan.reason)
            .with_facts(facts);
        let mut whom = ids(&plan.players);
        whom.extend(plan.addresses.iter().cloned());
        if !plan.addresses.is_empty() || !operators.is_empty() {
            question.players = whom;
            return Err(Stop::Ask(question));
        }
        who::question(call, whom, question)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(&input)?;
        let banned = plan.all();
        let mut answer = Answer {
            banned: Vec::new(),
            already_banned: plan.already.clone(),
            never_here: Vec::new(),
            undo: None,
        };
        if banned.is_empty() {
            return Ok(answer.into());
        }
        let never = plan.players.iter().filter(|who| {
            let has_played = OfflinePlayer::of(who.id).has_played();
            !has_played.unwrap_or(true) && !access::is_online(who.id)
        });
        answer.never_here = never.map(|who| who.name.clone()).collect();
        let back = unban::Input {
            players: ids(&plan.players),
            addresses: plan.addresses.clone(),
        };
        let kept = call.can_undo(New {
            about: format!("Banned: {}", listed(&banned)),
            how: again("players.unban", back),
            kept_bytes: None,
        })?;
        let mut work = || -> Result<(), Stop> {
            for who in &plan.players {
                access::ban(who, &plan.reason)?;
                answer.banned.push(who.name.clone());
            }
            for address in &plan.addresses {
                access::ban_address(address, &plan.reason)?;
                answer.banned.push(address.clone());
            }
            Ok(())
        };
        let done = work();
        super::part(done, !answer.banned.is_empty(), kept, &answer.banned).map(|undo| {
            answer.undo = Some(undo);
            answer.into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_have_a_maximum_like_players() {
        let many = |count: u32| -> Vec<_> {
            let all = (0..count).map(std::net::Ipv4Addr::from);
            all.map(|address| address.to_string()).collect()
        };
        assert_eq!(addresses(&many(100)).unwrap().len(), 100);
        assert!(addresses(&many(101)).unwrap_err().why().contains("100"));
        let twice = ["198.51.100.7".to_owned(), "::ffff:198.51.100.7".to_owned()];
        assert_eq!(addresses(&twice).unwrap(), ["198.51.100.7"]);
    }
}
