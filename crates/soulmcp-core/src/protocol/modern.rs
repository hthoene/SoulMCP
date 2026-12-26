//! The protocol from 2026-07-28 on: each request says which version it speaks and by whom it is
//! sent, and the head repeats what decides, so that both have to agree.

use serde_json::{Map, Value, json};

use super::form::{self, Given};
use super::{List, Read, Wish, Wrong, client, code, common, list, unknown};
use crate::told::unbase64;

/// The version.
pub const VERSION: &str = "2026-07-28";

const PREFIX: &str = "io.modelcontextprotocol/";
/// The extension with which a call can go on as a task.
pub const TASKS: &str = "io.modelcontextprotocol/tasks";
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

impl List {
    const ALL: [Self; 4] = [Self::Functions, Self::Prompts, Self::Resources, Self::Kinds];

    /// What stands in the messages about it, and how a request asks for them.
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Functions => ("tools", "toolsListChanged"),
            Self::Prompts => ("prompts", "promptsListChanged"),
            Self::Resources => ("resources", "resourcesListChanged"),
            Self::Kinds => ("events", "eventsListChanged"),
        }
    }
}

/// `events/poll`. Our marks are the numbers of events.
fn poll(params: &Map<String, Value>) -> Result<Wish, Wrong> {
    let wrong = |text| Wrong::new(400, code::PARAMS, text);
    let name = params.get("name").and_then(Value::as_str);
    let name = name.ok_or_else(|| wrong("name has to be a kind of event."))?;
    let after = match params.get("cursor") {
        None | Some(Value::Null) => None,
        Some(mark) => {
            let mark = mark.as_str().and_then(|mark| mark.parse().ok());
            Some(mark.ok_or_else(|| wrong("This cursor is unknown."))?)
        }
    };
    let number = |name: &str| params.get(name).and_then(Value::as_u64);
    Ok(Wish::Poll {
        name: name.to_owned(),
        after,
        limit: number("maxEvents"),
        since: number("maxAgeMs"),
    })
}

/// What only programs may ask that say they know tasks.
fn needs_tasks() -> Wrong {
    let text = "Your program has to say with this request that it knows tasks.";
    let extensions = json!({ "extensions": { (TASKS): {} } });
    Wrong::new(400, code::CANNOT, text).with(json!({ "requiredCapabilities": extensions }))
}

/// `tasks/get` and the like.
fn task(params: &Map<String, Value>, wish: impl FnOnce(String) -> Wish) -> Result<Wish, Wrong> {
    let id = params.get("taskId").and_then(Value::as_str);
    let id = id.map(|id| wish(id.to_owned()));
    id.ok_or_else(|| Wrong::new(400, code::PARAMS, "taskId has to be the id of a task."))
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
    let extensions = capabilities.and_then(|all| all.get("extensions"));
    let knows_tasks = extensions.is_some_and(|all| all.get(TASKS).is_some_and(Value::is_object));
    let is_about_tasks = method.starts_with("tasks/")
        || params
            .get("notifications")
            .is_some_and(|kinds| kinds.get("taskIds").is_some());
    if is_about_tasks && !knows_tasks {
        return Err(needs_tasks());
    }
    let wish = match method {
        "server/discover" => Wish::Discover,
        "subscriptions/listen" => {
            let kinds = params.get("notifications");
            let is_wanted = |list: &List| {
                let said = kinds.and_then(|kinds| kinds.get(list.names().1));
                said == Some(&Value::Bool(true))
            };
            Wish::Listen(List::ALL.into_iter().filter(is_wanted).collect())
        }
        "events/list" => list(Wish::Kinds, params)?,
        "events/poll" => poll(params)?,
        "tasks/get" => task(params, Wish::Task)?,
        "tasks/update" => task(params, Wish::UpdateTask)?,
        "tasks/cancel" => task(params, Wish::CancelTask)?,
        other => common(other, params).unwrap_or_else(|| Err(unknown(other)))?,
    };
    // The head repeats what a request is about.
    let about = match wish {
        Wish::Call { .. } | Wish::Prompt { .. } | Wish::Poll { .. } => Some("name"),
        Wish::Read(_) => Some("uri"),
        Wish::Task(_) | Wish::UpdateTask(_) | Wish::CancelTask(_) => Some("taskId"),
        _ => None,
    };
    if let Some(about) = about
        && head("mcp-name").and_then(plain).as_deref() != params.get(about).and_then(Value::as_str)
    {
        return Err(differs("Mcp-Name"));
    }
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
        knows_tasks,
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
pub fn listens(id: &Value, lists: &[List]) -> Value {
    let kinds = lists
        .iter()
        .map(|list| (list.names().1.to_owned(), true.into()));
    let kinds: Map<_, _> = kinds.collect();
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/subscriptions/acknowledged",
        "params": { "_meta": of_stream(id), "notifications": kinds },
    })
}

/// Tells that a list is another one now.
pub fn changed(id: &Value, list: List) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": format!("notifications/{}/list_changed", list.names().0),
        "params": { "_meta": of_stream(id) },
    })
}

/// What a stream ends with when we end it.
pub fn stream_ends(id: &Value) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("_meta".to_owned(), of_stream(id));
    result
}
