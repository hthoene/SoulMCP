use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{Player, raw};
use soulmcp_core::chat::Said;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::players::{listed, question};
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::ear::chat;

/// Messages in one call.
const MOST: usize = 100;

record! {
    /// Which messages.
    pub struct Input {
        /// The `id` of each in chat.read, up to 100.
        messages: Vec<u64>,
    }
}

record! {
    /// What became of it.
    pub struct Answer {
        /// How many messages were taken back.
        deleted: u32,
        /// How many players are online and see them no more.
        for_players: u32,
    }
}

pub struct Delete;

fn plan(call: &Call<'_>, input: &Input) -> Result<Vec<(u64, Said)>, Stop> {
    if input.messages.is_empty() || input.messages.len() > MOST {
        return Err(Stop::Refused(format!("Give 1 to {MOST} messages.")));
    }
    let sees_private = call.view.rights.sees_private();
    let chat = chat();
    let mut found: Vec<(u64, Said)> = Vec::new();
    for number in &input.messages {
        if found.iter().any(|(known, _)| known == number) {
            continue;
        }
        let said = chat.signed(*number, sees_private).ok_or_else(|| {
            Stop::Refused(format!(
                "There is no message {number} that can be taken back. chat.read gives an id to \
                 those that can: what players have signed, and not commands or what plugins say."
            ))
        })?;
        found.push((*number, said.clone()));
    }
    Ok(found)
}

impl Own for Delete {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Takes messages of players out of the chat, such as insults or spam: nobody \
            sees them any more. They stay in the log. It cannot be undone.";
        Tool::change("chat.delete", text).title("Delete chat messages")
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let plan = plan(call, input)?;
        let (mut ids, mut names) = (Vec::new(), Vec::new());
        for (_, said) in &plan {
            let id = soulkit::uuid::write(said.player.unwrap_or_default());
            if !ids.contains(&id) {
                ids.push(id);
                names.push(said.by.clone());
            }
        }
        let count = plan.len();
        let what = if count == 1 { "message" } else { "messages" };
        let text = format!(
            "Delete {count} {what} from the chat, of {}.",
            listed(&names)
        );
        question(call, ids, text.into())
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let plan = plan(call, &input)?;
        let players = Player::online().map_err(failed)?;
        for (number, said) in &plan {
            let signature = said.signature.as_deref().unwrap_or_default();
            for player in &players {
                // Whoever has just left sees it no more either.
                let _ = raw::players::delete_chat(player.uuid(), signature);
            }
            chat().is_deleted(*number);
        }
        let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        let answer = Answer {
            deleted: count(plan.len()),
            for_players: count(players.len()),
        };
        Ok(answer.into())
    }
}
