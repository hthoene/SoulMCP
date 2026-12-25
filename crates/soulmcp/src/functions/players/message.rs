use soulkit_api::tools::Tool;
use soulkit_api::{record, words};
use soulkit_server::sdk::{Player, Text};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::{Own, Reply, voice};
use super::who::{self, Known, listed, names};

/// Ticks a title takes to appear, and to go.
const FADE: (i32, i32) = (10, 20);

words! {
    /// Where players read it.
    pub enum Place {
        /// In the chat, with your name.
        Chat = "chat",
        /// Large in the middle of the screen, for a few words.
        Title = "title",
        /// Small above the hotbar, for a moment.
        Hotbar = "hotbar",
    }
}

record! {
    /// What to tell whom.
    pub struct Input {
        /// Their names or UUIDs; without it all in the game.
        players: Option<Vec<String>>,
        /// The words, in the language of the players: up to 256 letters, 60 for a title.
        text: String,
        /// Where they read it.
        place: Place = Place::Chat,
        /// A smaller line below a title.
        subtitle: Option<String>,
        /// How long a title stays, 1 to 60.
        seconds: u32 = 4,
    }
}

record! {
    /// Who has read it.
    pub struct Answer {
        /// How many players it was shown to.
        shown_to: u32,
        /// Those who were not in the game.
        not_online: Vec<String>,
    }
}

pub struct Message;

/// The text and the one below it, if they fit where they are shown.
fn texts(input: &Input) -> Result<(String, Option<String>), Stop> {
    let most = match &input.place {
        Place::Title => 60,
        Place::Hotbar => 100,
        Place::Chat | Place::Other(_) => 256,
    };
    if input.subtitle.is_some() && input.place != Place::Title {
        return Err(Stop::refused("Only a title has a subtitle."));
    }
    let subtitle = input.subtitle.as_deref();
    let subtitle = subtitle.map(|text| voice::clean(text, "subtitle", 100));
    Ok((
        voice::clean(&input.text, "text", most)?,
        subtitle.transpose()?,
    ))
}

fn to_whom(input: &Input) -> Result<(Vec<Known>, Vec<String>), Stop> {
    match &input.players {
        Some(names) => who::in_game(names),
        None => match who::online()? {
            all if all.is_empty() => Err(Stop::refused("Nobody is in the game.")),
            all => Ok((all, Vec::new())),
        },
    }
}

impl Own for Message {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Sends a message to one player, several or everybody in the game: in the chat, as a \
            title, or as a line above the hotbar (action bar). In the chat they see that it comes \
            from you, an AI agent.";
        Tool::change("players.message", text).title("Send players a message")
    }

    fn check(_: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (text, _) = texts(input)?;
        let (there, _) = to_whom(input)?;
        let whom = match &input.players {
            Some(_) => listed(&names(&there)),
            None => "everybody".to_owned(),
        };
        // Never a danger, however many read it: it is no more than a word in the chat.
        let question = Question::from(format!("Send a message to {whom}."));
        Ok(Some(question.with_words(&text)))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (text, subtitle) = texts(&input)?;
        let (there, not_online) = to_whom(&input)?;
        let (title, below) = (
            Text::plain(text.clone()),
            Text::plain(subtitle.unwrap_or_default()),
        );
        let stay = i32::try_from(input.seconds.clamp(1, 60) * 20).unwrap_or(FADE.1);
        let mut shown_to = 0;
        for who in there {
            let player = Player::new(who.id);
            let shown = match input.place {
                Place::Title => player.title(&title, &below, FADE.0, stay, FADE.1),
                Place::Hotbar => player.action_bar(title.clone()),
                Place::Chat | Place::Other(_) => {
                    voice::tell(call, player, &text)?;
                    Ok(())
                }
            };
            // Whoever has left meanwhile reads nothing.
            shown_to += u32::from(shown.is_ok());
        }
        let answer = Answer {
            shown_to,
            not_online,
        };
        Ok(answer.into())
    }
}
