//! The protocol before 2026-07-28, which begins with `initialize`. We give out no session, which
//! it allows, so there is none to lose; only a program that shows questions gets a name that says so.
//! When nobody speaks it any more, this file goes.

use serde_json::{Map, Value, json};

use super::form::{self, Given};
use super::{Read, Said, Wish, Wrong, call, client, list, unknown};

/// The versions, the newest one first.
pub const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// Whether it is one of them.
pub(super) fn is_one(version: &str) -> bool {
    VERSIONS.contains(&version)
}

/// The version we go on with when an agent would like this one.
pub fn agreed(version: &str) -> &'static str {
    let known = VERSIONS.iter().find(|known| **known == version);
    known.copied().unwrap_or(VERSIONS[0])
}

pub(super) fn read<'h>(
    head: impl Fn(&str) -> Option<&'h str>,
    method: &str,
    params: &Map<String, Value>,
) -> Result<Read, Wrong> {
    let mut program = None;
    let mut shows_questions = head("mcp-session-id").is_some_and(form::is_session);
    let wish = match method {
        "initialize" => {
            program = client(params.get("clientInfo"));
            shows_questions = form::is_shown(params.get("capabilities"));
            let version = params.get("protocolVersion").and_then(Value::as_str);
            Ok(Wish::Initialize(version.unwrap_or_default().to_owned()))
        }
        "ping" => Ok(Wish::Ping),
        "tools/list" => list(params),
        "tools/call" => call(params),
        other => Err(unknown(other)),
    };
    // What was understood is answered with 200, also an error.
    let wish = wish.map_err(|wrong| Wrong {
        status: 200,
        ..wrong
    })?;
    Ok(Read {
        client: program,
        shows_questions,
        given: None,
        wish,
    })
}

/// A message that answers one of ours.
pub(super) fn answer(message: &Map<String, Value>) -> Said {
    let token = message.get("id").and_then(Value::as_str);
    token.map_or(Said::Notice, |token| {
        Said::Reply(Given {
            token: token.to_owned(),
            reply: Some(form::reply(message.get("result"))),
        })
    })
}

/// Asks whoever sits at the program. It goes through the stream of the call it is about.
pub fn asks(token: &str, text: &str) -> Value {
    json!({
        "jsonrpc": "2.0", "id": token, "method": "elicitation/create", "params": form::form(text),
    })
}

/// Takes such a question back.
pub fn is_settled(token: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": token, "reason": "The question is settled." },
    })
}

/// The answer to the request with this id.
pub fn result(id: &Value, result: Map<String, Value>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": Value::Object(result) })
}
