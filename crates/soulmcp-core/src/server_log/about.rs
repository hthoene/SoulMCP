//! What a line of the log is about, as far as not everybody may read it.
//!
//! Plugins write the chat and who comes in forms of their own. So a line counts as chat in doubt: if
//! the name of a player stands near its beginning, and behind it a sign as before something said.

/// What a line is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum About {
    /// Something a player has said for everybody.
    Chat,
    /// Somebody has joined or left.
    Coming,
    /// Anything else.
    Other,
}

/// In front of what somebody has said without a signature, which the server notes.
const UNSIGNED: &str = "[Not Secure] ";
/// Words among which the name of whoever says something is.
const NEAR: usize = 4;
/// What the server and the usual plugins write when somebody comes or goes.
const COMINGS: [&str; 9] = [
    " logged in from ",
    " logged in with entity id ",
    " joined the game",
    " left the game",
    " lost connection: ",
    ") disconnected: ",
    " is back after the restart",
    "UUID of player ",
    "Disconnecting ",
];

impl About {
    /// `is_player` is only asked about words that stand where a name would.
    pub(super) fn of(text: &str, is_player: &dyn Fn(&str) -> bool) -> Self {
        let line = text.lines().next().unwrap_or_default();
        if is_chat(line, is_player) {
            Self::Chat
        } else if COMINGS.iter().any(|part| line.contains(part)) {
            Self::Coming
        } else {
            Self::Other
        }
    }
}

fn is_chat(line: &str, is_player: &dyn Fn(&str) -> bool) -> bool {
    if line.starts_with(UNSIGNED) || line.starts_with('<') && line.contains("> ") {
        return true;
    }
    let line = line.strip_prefix("System chat: ").unwrap_or(line);
    let words: Vec<_> = line.split_whitespace().take(NEAR + 1).collect();
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let is_sign = |text: &str| text.contains([':', '»', '>', '|', '→', '›']);
    words.iter().take(NEAR).enumerate().any(|(at, word)| {
        let name = word.trim_matches(|c| !is_part(c));
        let Some((before, behind)) = word.split_once(name).filter(|_| !name.is_empty()) else {
            return false;
        };
        let first = words.first().copied().unwrap_or_default();
        let is_said = match (at, before, behind) {
            // `<Ann> hello`, and `[Ann] hello` of `/say`.
            (_, "<", ">") | (0, "[", "]") => true,
            // `[Ann: Set the time to 1000]` is what an operator has done.
            (0, "[", _) => false,
            // `Kicked Ann: Spam`
            (1, ..) if first == "Kicked" || first == "Banned" => false,
            // `* Ann waves`
            (1, "", _) if first == "*" => true,
            _ => {
                let next = words.get(at + 1).copied().unwrap_or_default();
                is_sign(behind) || behind.is_empty() && !next.contains(is_part) && is_sign(next)
            }
        };
        // Players of Bedrock often have a dot in front.
        is_said && (is_player(name) || is_player(&format!(".{name}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_known_by_their_form() {
        let about = |line| About::of(line, &|name| ["Ann", ".Ben"].contains(&name));
        for line in [
            "[Not Secure] anything",
            "<[VIP] Somebody> hello",
            "[Ann] hello",
            "* Ann waves",
            "Ann: hello",
            "[VIP] ~Ann » hello",
            "[G] [VIP] Ann > Cem lost connection: no",
            "System chat: .Ben: hello",
            "-> [Red] <Ann> hello",
        ] {
            assert_eq!(about(line), About::Chat, "{line}");
        }
        for line in [
            "Ann (797bad90-405a-3b0c-bc6e-c386fcab7958) logged in from 127.0.0.1:5",
            "Ann[127.0.0.1:5] logged in with entity id 7 at (1, 2, 3)",
            "System chat: Ann joined the game",
            "Ann lost connection: Disconnected",
            "Ann (797bad90-405a-3b0c-bc6e-c386fcab7958) disconnected: Timed out",
        ] {
            assert_eq!(about(line), About::Coming, "{line}");
        }
        for line in [
            "",
            "Cem: hello",
            "Ann issued server command: /give Ann stone",
            "System chat: [Ann: Set the time to 1000]",
            "System chat: Kicked Ann: Spam",
            "[shop] Loaded 12 goods",
            "Can't keep up! 2034 ms behind",
            "database disconnected: closed",
        ] {
            assert_eq!(about(line), About::Other, "{line}");
        }
    }
}
