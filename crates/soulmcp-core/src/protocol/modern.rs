//! The protocol from 2026-07-28 on: each request says which version it speaks and by whom it is
//! sent, and the head repeats what decides, so that both have to agree.

use serde_json::{Map, Value, json};

use super::form::{self, Given};
use super::{Read, Wish, Wrong, call, client, code, list, unknown};
use crate::told::unbase64;

/// The version.
pub const VERSION: &str = "2026-07-28";

const PREFIX: &str = "io.modelcontextprotocol/";
/// What we call the question among those of a request. There is only this one.
const QUESTION: &str = "question";

fn meta<'a>(params: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    params.get("_meta")?.get(format!("{PREFIX}{name}"))
}

/// Whether the parameters say which version they are of.
pub(super) fn is_said(params: &Map<String, Value>) -> bool {
    meta(params, "protocolVersion").is_some()
}

/// A header that may be written as Base64, because names can hold what a head cannot.
fn plain(value: &str) -> Option<String> {
    let coded = value.strip_prefix("=?base64?");
    match coded.and_then(|value| value.strip_suffix("?=")) {
        Some(coded) => String::from_utf8(unbase64(coded)?).ok(),
        None => Some(value.to_owned()),
    }
}

pub(super) fn read<'h>(
    head: impl Fn(&str) -> Option<&'h str>,
    method: &str,
    params: &Map<String, Value>,
) -> Result<Read, Wrong> {
    let said = head("mcp-protocol-version");
    let version = meta(params, "protocolVersion").and_then(Value::as_str);
    let missing = |name| {
        let text = format!("_meta has to hold {PREFIX}{name}.");
        Wrong::new(400, code::PARAMS, text)
    };
    let differs = |name: &str| {
        let text = format!("The header {name} is missing or says something else than the body.");
        Wrong::new(400, code::HEADER, text)
    };
    let asked = version.or(said).unwrap_or_default();
    if said.is_some() && version.is_some() && said != version {
        return Err(differs("MCP-Protocol-Version"));
    }
    if asked != VERSION {
        let mut wrong = Wrong::new(400, code::VERSION, "This version is not spoken here.");
        let asked: String = asked.chars().take(40).collect();
        wrong.data = Some(json!({ "supported": super::VERSIONS, "requested": asked }));
        return Err(wrong);
    }
    if version.is_none() {
        return Err(missing("protocolVersion"));
    }
    if said.is_none() {
        return Err(differs("MCP-Protocol-Version"));
    }
    if head("mcp-method") != Some(method) {
        return Err(differs("Mcp-Method"));
    }
    let capabilities = meta(params, "clientCapabilities");
    if !capabilities.is_some_and(Value::is_object) {
        return Err(missing("clientCapabilities"));
    }
    let wish = match method {
        "server/discover" => Wish::Discover,
        "tools/list" => list(params)?,
        "tools/call" => {
            let wish = call(params)?;
            let named = params.get("name").and_then(Value::as_str);
            if head("mcp-name").and_then(plain).as_deref() != named {
                return Err(differs("Mcp-Name"));
            }
            wish
        }
        "subscriptions/listen" => {
            let kinds = params.get("notifications");
            let functions = kinds.and_then(|kinds| kinds.get("toolsListChanged"));
            Wish::Listen(functions == Some(&Value::Bool(true)))
        }
        other => return Err(unknown(other)),
    };
    // It stands beside the fields of the function, so no model can write it.
    let given = params.get("requestState").and_then(Value::as_str);
    let given = given.map(|token| {
        let replies = params.get("inputResponses");
        let reply = replies.and_then(|replies| replies.get(QUESTION));
        Given {
            token: token.to_owned(),
            reply: reply.map(|reply| form::reply(Some(reply))),
        }
    });
    Ok(Read {
        client: client(meta(params, "clientInfo")),
        shows_questions: form::is_shown(capabilities),
        given,
        wish,
    })
}

/// Asks whoever sits at the program: it makes the same call once more, with their answer and the
/// token.
pub fn asks(token: &str, text: &str) -> Map<String, Value> {
    let question = json!({ "method": "elicitation/create", "params": form::form(text) });
    let mut result = Map::new();
    result.insert("resultType".to_owned(), "input_required".into());
    result.insert("inputRequests".to_owned(), json!({ (QUESTION): question }));
    result.insert("requestState".to_owned(), token.into());
    result
}

/// Adds what every result says.
pub(super) fn complete(result: &mut Map<String, Value>, ours: &Value) {
    let kind = result.entry("resultType");
    kind.or_insert_with(|| "complete".into());
    let meta = result.entry("_meta").or_insert_with(|| json!({}));
    if let Value::Object(meta) = meta {
        meta.insert(format!("{PREFIX}serverInfo"), ours.clone());
    }
}

/// What a stream that listens tells of itself: the request it answers.
fn of_stream(id: &Value) -> Value {
    json!({ (format!("{PREFIX}subscriptionId")): id })
}

/// The first message of a stream that listens: what it will tell.
pub fn listens(id: &Value, functions: bool) -> Value {
    let kinds = if functions {
        json!({ "toolsListChanged": true })
    } else {
        json!({})
    };
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/subscriptions/acknowledged",
        "params": { "_meta": of_stream(id), "notifications": kinds },
    })
}

/// Tells that the functions are other ones now.
pub fn functions_changed(id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/tools/list_changed",
        "params": { "_meta": of_stream(id) },
    })
}

/// What a stream ends with when we end it.
pub fn stream_ends(id: &Value) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("_meta".to_owned(), of_stream(id));
    result
}
