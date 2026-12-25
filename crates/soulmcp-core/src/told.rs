//! What a function answers, and what an agent is told of it.

use serde_json::{Map, Value, json};

/// A picture as a file of its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// `image/png`.
    pub kind: &'static str,
    /// The file.
    pub bytes: Vec<u8>,
}

/// What a function answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// The fields it describes.
    pub data: Value,
    /// What there is to see.
    pub picture: Option<Picture>,
}

impl From<Value> for Done {
    fn from(data: Value) -> Self {
        let picture = None;
        Self { data, picture }
    }
}

/// Why a function has not done what was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Nothing has happened: a person should agree first, and this is what they are asked.
    Ask(String),
    /// Nothing has happened, and why.
    Refused(String),
    /// Something is wrong, and what.
    Failed(String),
    /// It may have happened or not.
    Unclear(String),
}

impl Stop {
    /// Nothing has happened, and why.
    pub fn refused(why: impl Into<String>) -> Self {
        Self::Refused(why.into())
    }
}

/// What an agent is told after a call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// Fields, for programs. They are told as text, too.
    pub data: Option<Value>,
    /// A sentence, if there are no fields.
    pub text: String,
    /// What there is to see.
    pub picture: Option<Picture>,
    /// Whether the call has not done what was asked.
    pub is_error: bool,
}

impl Told {
    /// A sentence about what went wrong.
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
            ..Self::default()
        }
    }

    /// Fields.
    pub fn fields(data: Value) -> Self {
        Self {
            data: Some(data),
            ..Self::default()
        }
    }

    /// What a function has answered, unless it is longer than an agent should read. That is said
    /// with its beginning, never cut in silence.
    pub fn done(done: Done, most: usize) -> Self {
        let Done { data, picture } = done;
        let length = data.to_string().len();
        if length > most {
            let start: String = data.to_string().chars().take(most / 2).collect();
            return Self::error(format!(
                "It has run, but its answer has {} kB and at most {} kB are passed on. Ask for \
                 less, for example with a smaller limit. The answer begins: {start}",
                length.div_ceil(1000),
                most / 1000
            ));
        }
        Self {
            data: Some(data),
            picture,
            ..Self::default()
        }
    }

    /// The result as MCP has it.
    pub fn result(&self) -> Map<String, Value> {
        let mut content = Vec::new();
        if let Some(picture) = &self.picture {
            content.push(json!({
                "type": "image", "mimeType": picture.kind, "data": base64(&picture.bytes),
            }));
        }
        let text = self
            .data
            .as_ref()
            .map_or_else(|| self.text.clone(), Value::to_string);
        content.push(json!({ "type": "text", "text": text }));
        let mut result = Map::new();
        result.insert("content".to_owned(), content.into());
        if let Some(data) = &self.data {
            result.insert("structuredContent".to_owned(), data.clone());
        }
        result.insert("isError".to_owned(), self.is_error.into());
        result
    }
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes as text, as RFC 4648 describes it.
fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .fold(0, |all, byte| all << 8 | u32::from(*byte));
        let all = all << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = LETTERS.get((all >> (18 - 6 * place) & 63) as usize);
            let letter = letter.filter(|_| place <= three.len());
            text.push(letter.map_or('=', |letter| char::from(*letter)));
        }
    }
    text
}

/// The bytes of such a text; `None` if it is none.
pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let letters = text.trim_end_matches('=').bytes();
    let (mut bytes, mut all, mut bits) = (Vec::new(), 0_u32, 0);
    for letter in letters {
        let value = LETTERS.iter().position(|known| *known == letter)?;
        all = all << 6 | u32::try_from(value).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((all >> bits).to_le_bytes()[0]);
            all &= (1 << bits) - 1;
        }
    }
    (all == 0 && bits < 6).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_comes_back() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
            assert_eq!(unbase64(text), Some(bytes.as_bytes().to_vec()));
        }
        assert_eq!(unbase64("Z g="), None);
        assert_eq!(unbase64("Z"), None);
    }

    #[test]
    fn a_long_answer_is_not_cut_in_silence() {
        let data = json!({ "list": vec!["é"; 2000] });
        let done = |data| Done {
            data,
            picture: None,
        };
        let told = Told::done(done(data), 4000);
        assert!(told.is_error && told.data.is_none() && told.text.contains("It has run, but"));
        let told = Told::done(done(json!({ "a": 1 })), 4000).result();
        assert_eq!(told["structuredContent"]["a"], 1);
        assert_eq!(told["content"][0]["text"], "{\"a\":1}");
    }
}
