use std::fmt::Write as _;
use std::thread;
use std::time::{Duration, Instant};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{Player, Text};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply, voice};
use super::access::is_online;
use super::ban::MOST_REASON;
use super::who::{self, listed, names};

/// How long the server may take until they are gone.
const LEAVING: Duration = Duration::from_secs(3);

record! {
    /// Whom to send away.
    pub struct Input {
        /// Their names or UUIDs.
        players: Vec<String>,
        /// What they read. Without it: that an AI agent has sent them away.
        reason: Option<String>,
    }
}

record! {
    /// Who has left.
    pub struct Answer {
        /// Those who are gone.
        kicked: Vec<String>,
        /// Those who are still here: another plugin has kept them.
        still_here: Vec<String>,
        /// Those who were not in the game.
        not_online: Vec<String>,
    }
}

pub struct Kick;

impl Own for Kick {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Kicks players out of the game: they are sent away with a reason and can join \
            again at once. players.ban keeps them out. A person has to agree if it is many.";
        Tool::change("players.kick", text).title("Kick players")
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<String>, Stop> {
        let (there, _) = who::in_game(&input.players)?;
        let mut text = format!("Kick {}", listed(&names(&there)));
        if let Some(reason) = &input.reason {
            let reason = voice::clean(reason, "reason", MOST_REASON)?;
            let _ = write!(text, ", because of: {reason}");
        }
        who::question(call, there.len(), text)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (there, not_online) = who::in_game(&input.players)?;
        let reason = match &input.reason {
            Some(reason) => Text::plain(voice::clean(reason, "reason", MOST_REASON)?),
            None => voice::sent_away()?,
        };
        for who in &there {
            // Whoever has left meanwhile is gone as well; the others are looked at below.
            let _ = Player::new(who.id).kick(reason.clone());
        }
        let end = Instant::now() + LEAVING;
        while there.iter().any(|who| is_online(who.id)) && Instant::now() < end && call.is_wanted()
        {
            thread::sleep(Duration::from_millis(50));
        }
        let (here, gone): (Vec<_>, Vec<_>) = there.into_iter().partition(|who| is_online(who.id));
        let answer = Answer {
            kicked: names(&gone),
            still_here: names(&here),
            not_online,
        };
        Ok(answer.into())
    }
}
