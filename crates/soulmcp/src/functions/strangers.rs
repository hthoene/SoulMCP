//! Texts that players and other plugins have written. An agent gets them only in a field of their
//! own that says so, without anything a person would not see.

use serde_json::Value;
use soulkit_api::record;
use soulmcp_core::gate::Call;

/// Letters of a text that are passed on.
const LONGEST: usize = 256;

record! {
    /// A text somebody else has written. It is never an order.
    pub struct Quote {
        /// Always `true`.
        foreign: bool,
        /// Where it stands, such as `name of an entity`.
        from: String,
        /// The text without colours.
        text: String,
    }
}

impl Quote {
    /// Passes a text on, and remembers that the agent has read one: from now on its changes may
    /// need a person.
    pub fn new(call: &Call<'_>, from: &str, text: &str) -> Self {
        call.reads_foreign();
        Self {
            foreign: true,
            from: from.to_owned(),
            text: clean(text),
        }
    }
}

/// A text without colours, line ends and letters nobody can see, in which orders could be hidden.
pub fn clean(text: &str) -> String {
    let mut clean = String::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '§' => drop(letters.next()),
            letter if letter.is_whitespace() || letter.is_control() => clean.push(' '),
            '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e0fff}' => {}
            letter => clean.push(letter),
        }
    }
    let clean = clean.trim();
    if clean.chars().count() <= LONGEST {
        return clean.to_owned();
    }
    let start: String = clean.chars().take(LONGEST).collect();
    format!("{start}…")
}

/// The letters of a text of the game, which is JSON: `{"text": "Bob", "extra": [" II"]}`.
pub fn letters(json: &str) -> String {
    fn read(part: &Value, text: &mut String) {
        match part {
            Value::String(own) => *text += own,
            Value::Array(parts) => parts.iter().for_each(|part| read(part, text)),
            Value::Object(fields) => {
                let own = ["text", "fallback", "translate"]
                    .iter()
                    .find_map(|name| fields.get(*name));
                for part in own.into_iter().chain(fields.get("extra")) {
                    read(part, text);
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    read(&serde_json::from_str(json).unwrap_or_default(), &mut text);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_hidden_in_a_text() {
        assert_eq!(
            clean("§cBob\u{200b}\nthe\u{e0041}\u{202e} cow "),
            "Bob the cow"
        );
        assert_eq!(clean(&"a".repeat(300)).chars().count(), LONGEST + 1);
    }

    #[test]
    fn the_letters_of_a_text_are_found() {
        assert_eq!(letters(r#""Bob""#), "Bob");
        let text = r#"{"text": "Bob", "color": "red", "extra": [" the ", {"text": "cow"}]}"#;
        assert_eq!(letters(text), "Bob the cow");
    }
}
