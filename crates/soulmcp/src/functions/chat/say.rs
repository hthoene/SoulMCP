use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::chat::Said;
use soulmcp_core::gate::{Call, now};
use soulmcp_core::told::{Question, Stop};

use super::super::{Own, Reply, voice};
use super::ear::chat;

/// Letters of a message, as many as a player can write.
const MOST_LETTERS: usize = 256;

record! {
    /// What to say.
    pub struct Input {
        /// The words, in the language of the players: one line, up to 256 letters.
        text: String,
    }
}

record! {
    /// What became of it.
    pub struct Answer {
        /// How many players are online and read it.
        read_by: u32,
    }
}

pub struct Say;

impl Own for Say {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Says something in the chat to all players. They see your name and that you are \
            an AI agent. players.message writes to single players, or shows a title.";
        Tool::change("chat.say", text).title("Say in the chat")
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let text = voice::clean(&input.text, "text", MOST_LETTERS)?;
        let question = Question::from("Say something in the chat to everybody.");
        Ok(Some(question.with_words(&text)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let text = voice::clean(&input.text, "text", MOST_LETTERS)?;
        let read_by = voice::say(call, &text)?;
        chat().keep(Said {
            at: now(),
            by: call.view.key.name.clone(),
            player: None,
            to: None,
            text,
            signature: None,
        });
        Ok(Answer { read_by }.into())
    }
}
