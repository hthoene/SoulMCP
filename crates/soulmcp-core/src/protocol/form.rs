//! Questions to whoever sits at the program of an agent. MCP calls them elicitation. How they get
//! there and back differs between [`modern`](super::modern) and [`legacy`](super::legacy).

use serde_json::{Value, json};

/// The field of the form.
const FIELD: &str = "agree";
/// How the name of an older program begins that shows questions. It says so only once, and gives this
/// name with everything it sends then, also after we were started anew.
const SHOWS: &str = "asks-";
/// Letters of such a name at most.
const MOST_SESSION: usize = 64;

/// What somebody has answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// They agree.
    Yes,
    /// They do not.
    No,
    /// They have closed the question without an answer.
    Nothing,
}

/// An answer, and to what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    /// What we have named the question. Only the program that was asked knows it.
    pub token: String,
    /// The answer. `None` if the program has left it out.
    pub reply: Option<Reply>,
}

/// The form with this text. The no stands first, since some programs begin there, and an empty form
/// would be a yes with a single key.
pub(super) fn form(text: &str) -> Value {
    json!({
        "message": text,
        "requestedSchema": {
            "type": "object",
            "properties": {
                (FIELD): { "type": "string", "title": "Your answer", "enum": ["no", "yes"] },
            },
            "required": [FIELD],
        },
    })
}

/// Reads what comes back. Only a chosen yes is one.
pub(super) fn reply(result: Option<&Value>) -> Reply {
    let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or_default().to_owned();
    let action = text(result.and_then(|result| result.get("action")));
    let content = result.and_then(|result| result.get("content"));
    let chosen = text(content.and_then(|content| content.get(FIELD)));
    match (action.as_str(), chosen.as_str()) {
        ("accept", "yes") => Reply::Yes,
        ("accept", "no") | ("decline", _) => Reply::No,
        _ => Reply::Nothing,
    }
}

/// Whether a program says of itself that it shows such questions. One that names no kind means
/// forms.
pub(super) fn is_shown(capabilities: Option<&Value>) -> bool {
    let kinds = capabilities.and_then(|all| all.get("elicitation"));
    let kinds = kinds.and_then(Value::as_object);
    kinds.is_some_and(|kinds| kinds.is_empty() || kinds.contains_key("form"))
}

/// The name for an older program that shows questions.
pub fn session(random: &str) -> String {
    format!("{SHOWS}{random}")
}

/// Whether a program was given this name.
pub fn is_session(name: &str) -> bool {
    name.starts_with(SHOWS) && name.len() <= MOST_SESSION
}
