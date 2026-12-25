//! What agents say to players. Everybody can see that it comes from an agent, and from which.

use std::sync::{Arc, PoisonError, RwLock};

use soulkit::command::Sender;
use soulkit::message::Message;
use soulkit_server::sdk::{Player, Text};
use soulkit_server::texts::Texts;
use soulmcp_core::gate::Call;
use soulmcp_core::hide::is_invisible;
use soulmcp_core::told::Stop;

static TEXTS: RwLock<Option<Arc<Texts>>> = RwLock::new(None);

/// Takes the texts of the plugin once they are there, and gives them back at the end.
pub fn use_texts(texts: Option<Arc<Texts>>) {
    *TEXTS.write().unwrap_or_else(PoisonError::into_inner) = texts;
}

fn texts() -> Result<Arc<Texts>, Stop> {
    let texts = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
    texts
        .clone()
        .ok_or_else(|| Stop::refused("SoulMCP is stopping."))
}

/// A text of an agent in one line, without what could dress it up as something else.
pub fn clean(text: &str, name: &str, most: usize) -> Result<String, Stop> {
    let lines = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let is_shown = |c: &char| !is_invisible(*c) && *c != '§';
    let text: String = lines.chars().filter(is_shown).collect();
    let text = text.trim();
    if text.is_empty() {
        return Err(Stop::Refused(format!("{name} is empty.")));
    }
    match text.chars().count() {
        count if count > most => Err(Stop::Refused(format!(
            "{name} has {count} letters, and {most} are the most players can read there."
        ))),
        _ => Ok(text.to_owned()),
    }
}

/// Says something in the chat for everybody, and answers how many players read it.
pub fn say(call: &Call<'_>, text: &str) -> Result<u32, Stop> {
    let players = Player::online().map_err(super::tick::failed)?;
    let line = line("agent.says", call, text);
    let texts = texts()?;
    texts.send(Sender::Console, vec![line.clone()]);
    for player in &players {
        let to = Sender::Player(player.uuid().to_u128());
        texts.send(to, vec![line.clone()]);
    }
    Ok(u32::try_from(players.len()).unwrap_or(u32::MAX))
}

/// Says something in the chat of one player.
pub fn tell(call: &Call<'_>, player: Player, text: &str) -> Result<(), Stop> {
    let to = Sender::Player(player.uuid().to_u128());
    texts()?.send(to, vec![line("agent.tells", call, text)]);
    Ok(())
}

fn line(key: &'static str, call: &Call<'_>, text: &str) -> Message {
    let name = Message::text(call.view.key.name.clone());
    Message::new(key).arg(name).arg(Message::text(text))
}

/// What somebody reads who has to leave and was given no reason.
pub fn sent_away() -> Result<Text, Stop> {
    Ok(texts()?.text(&Message::new("agent.sent-away"), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_cannot_pretend_to_be_somebody_else() {
        let text = clean(" a\n\u{202e}§cb\t c ", "text", 6).unwrap();
        assert_eq!(text, "a cb c");
        for wrong in ["", " \n", "\u{200b}", "1234567"] {
            assert!(clean(wrong, "text", 6).is_err());
        }
    }
}
