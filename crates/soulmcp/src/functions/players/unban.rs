use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::players::{Ban, Banned};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::undo;
use super::super::{Own, Reply};
use super::access;
use super::ban::addresses;
use super::who::{self, listed};

record! {
    /// Whom to let back in.
    pub struct Input {
        /// Names or UUIDs.
        players: Vec<String> = Vec::new(),
        /// Addresses such as `198.51.100.7`.
        addresses: Vec<String> = Vec::new(),
    }
}

record! {
    /// Who may join again.
    pub struct Answer {
        /// Those whose ban was lifted.
        unbanned: Vec<String>,
        /// Those who were not banned; nothing has changed for them. players.bans says who is.
        not_banned: Vec<String>,
        /// The number with which undo.run bans them again, for the same reason.
        undo: Option<u64>,
        /// What else you should know.
        note: Option<String>,
    }
}

pub struct Unban;

/// The name of whoever is banned.
fn name(ban: &Ban) -> String {
    match &ban.who {
        Banned::Player { id, name } if name.is_empty() => soulkit::uuid::write(*id),
        Banned::Player { name, .. } => name.clone(),
        Banned::Address(address) => address.clone(),
    }
}

/// The bans that are meant, and who is not banned at all.
fn plan(input: &Input) -> Result<(Vec<Ban>, Vec<String>), Stop> {
    if input.players.is_empty() && input.addresses.is_empty() {
        return Err(Stop::refused("Name at least one player or address."));
    }
    let bans = access::bans()?;
    let (mut found, mut others) = (Vec::<Ban>::new(), Vec::new());
    let mut take = |ban: Option<&Ban>, text: &str| match ban {
        Some(ban) if !found.contains(ban) => found.push(ban.clone()),
        Some(_) => {}
        None => others.push(text.to_owned()),
    };
    for text in input.players.iter().map(|text| text.trim()) {
        // They may have had another name when they were banned.
        let known = who::here(text).map(|who| who.id.to_u128());
        let known = known.or_else(|| soulkit::uuid::read(text));
        let is_it = |ban: &&Ban| {
            matches!(&ban.who, Banned::Player { id, name }
                if name.eq_ignore_ascii_case(text) || known == Some(*id))
        };
        take(bans.iter().find(is_it), text);
    }
    for address in addresses(&input.addresses)? {
        let is_it = |ban: &&Ban| ban.who == Banned::Address(address.clone());
        take(bans.iter().find(is_it), &address);
    }
    Ok((found, others))
}

impl Own for Unban {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Lifts the ban of players or addresses (pardon): they can join again. Says who was \
            not banned at all.";
        Tool::change("players.unban", text)
            .title("Let banned players in")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (bans, _) = plan(input)?;
        if bans.is_empty() {
            return Ok(None);
        }
        let names: Vec<_> = bans.iter().map(name).collect();
        let whom = bans.iter().map(|ban| match &ban.who {
            Banned::Player { id, .. } => soulkit::uuid::write(*id),
            Banned::Address(address) => address.clone(),
        });
        let question = format!("Lift the ban of {}.", listed(&names)).into();
        who::question(call, whom.collect(), question)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (bans, not_banned) = plan(&input)?;
        let mut answer = Answer {
            unbanned: Vec::new(),
            not_banned,
            undo: None,
            note: None,
        };
        if bans.is_empty() {
            return Ok(answer.into());
        }
        let names: Vec<_> = bans.iter().map(name).collect();
        // Brought back it would last for ever, which nobody has decided.
        let (ending, lasting): (Vec<_>, Vec<_>) =
            bans.iter().cloned().partition(|ban| ban.until.is_some());
        if !ending.is_empty() {
            let ending: Vec<_> = ending.iter().map(name).collect();
            answer.note = Some(format!(
                "The ban of {} had an end, and such a ban cannot be brought back.",
                listed(&ending)
            ));
        }
        let kept = if lasting.is_empty() {
            None
        } else {
            Some(call.can_undo(New {
                about: format!("The ban was lifted of: {}", listed(&names)),
                how: undo::bans(&lasting),
                kept_bytes: None,
            })?)
        };
        let mut work = || -> Result<(), Stop> {
            for ban in &bans {
                access::unban(&ban.who)?;
                answer.unbanned.push(name(ban));
            }
            Ok(())
        };
        let done = work();
        let has_begun = !answer.unbanned.is_empty();
        match kept {
            Some(kept) => {
                answer.undo = Some(super::part(done, has_begun, kept, &answer.unbanned)?);
            }
            None => done?,
        }
        Ok(answer.into())
    }
}
