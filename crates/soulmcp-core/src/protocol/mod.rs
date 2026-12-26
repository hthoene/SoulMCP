//! The messages of MCP: a request in one form for all versions of the protocol, and its answer in
//! that of the agent.
//!
//! There are two ways to begin. [`modern`] requests say in each one which version they speak;
//! [`legacy`] ones agree on it first. Neither leaves anything behind that a later request needs,
//! so an agent can come back after a restart as if nothing had been.

pub mod form;
pub mod legacy;
pub mod modern;

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use form::Given;

/// Codes of errors, by JSON-RPC and MCP.
pub mod code {
    /// The body is no JSON.
    pub const PARSE: i32 = -32700;
    /// It is no request.
    pub const REQUEST: i32 = -32600;
    /// There is no such method.
    pub const METHOD: i32 = -32601;
    /// The parameters are wrong, or there is no such function.
    pub const PARAMS: i32 = -32602;
    /// The head says something else than the body.
    pub const HEADER: i32 = -32020;
    /// It needs something the program does not say that it can.
    pub const CANNOT: i32 = -32021;
    /// This version is not spoken here.
    pub const VERSION: i32 = -32022;
    /// There is no such kind of event.
    pub const UNKNOWN: i32 = -32023;
    /// Something here is broken.
    pub const BROKEN: i32 = -32603;
}

/// All versions that are spoken, the best one first.
pub const VERSIONS: [&str; 4] = [
    modern::VERSION,
    legacy::VERSIONS[0],
    legacy::VERSIONS[1],
    legacy::VERSIONS[2],
];

/// How an agent speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    /// Each request stands alone.
    Modern,
    /// It has begun with `initialize`.
    Legacy,
}

/// What an agent wants.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// To know who we are.
    Discover,
    /// The same in the older versions, with the one it would like.
    Initialize(String),
    /// To know whether we are there.
    Ping,
    /// The list of its functions.
    List,
    /// To call a function.
    Call {
        /// Its name.
        name: String,
        /// Its fields.
        input: Value,
    },
    /// To hear of changes in these lists.
    Listen(Vec<List>),
    /// The list of what it can read by an address.
    Resources,
    /// The list of addresses with blanks.
    Templates,
    /// To read what stands at this address.
    Read(String),
    /// The list of ready-made tasks.
    Prompts,
    /// A ready-made task.
    Prompt {
        /// Its name.
        name: String,
        /// What belongs into its blanks.
        given: BTreeMap<String, String>,
    },
    /// The list of kinds of events.
    Kinds,
    /// How far a call is that goes on as a task, by the id of the task.
    Task(String),
    /// To answer what such a task asks. Ours ask nothing.
    UpdateTask(String),
    /// To end such a task.
    CancelTask(String),
    /// What has happened.
    Poll {
        /// The kind.
        name: String,
        /// Where the answer before has ended; `None` for the first time.
        after: Option<u64>,
        /// How many events it takes at most.
        limit: Option<u64>,
        /// How old they may be, in milliseconds.
        since: Option<u64>,
    },
}

/// A list of which a stream tells that it is another one now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// The functions.
    Functions,
    /// The ready-made tasks.
    Prompts,
    /// What can be read by an address.
    Resources,
    /// The kinds of events.
    Kinds,
}

/// A request.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// Its number or text, which the answer repeats.
    pub id: Value,
    /// How it speaks.
    pub era: Era,
    /// What the program calls itself, if this request says so.
    pub client: Option<String>,
    /// Whether that program shows questions to whoever sits at it.
    pub shows_questions: bool,
    /// Whether that program takes a task as the answer to a call.
    pub knows_tasks: bool,
    /// What somebody there has answered, if this is the call they were asked about once more.
    pub given: Option<Given>,
    /// What it wants.
    pub wish: Wish,
}

/// What a message is.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A request.
    Ask(Ask),
    /// The answer to a question of ours.
    Reply(Given),
    /// The program does not wait any more for the answer to the request with this id.
    Cancelled(Value),
    /// Something that nobody waits for.
    Notice,
}

/// What a request says beside its id.
struct Read {
    client: Option<String>,
    shows_questions: bool,
    knows_tasks: bool,
    given: Option<Given>,
    wish: Wish,
}

/// Something that is wrong with a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Wrong {
    /// The status of HTTP.
    pub status: u16,
    /// The request it belongs to, if that can be said.
    pub id: Value,
    code: i32,
    text: String,
    data: Option<Value>,
}

impl Wrong {
    /// An error with one of the [codes](code).
    pub fn new(status: u16, code: i32, text: impl Into<String>) -> Self {
        Self {
            status,
            id: Value::Null,
            code,
            text: text.into(),
            data: None,
        }
    }

    /// Says more, for programs.
    #[must_use]
    pub fn with(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    fn of(mut self, id: &Value) -> Self {
        self.id = id.clone();
        self
    }

    /// The error as a message.
    pub fn message(&self) -> Value {
        let mut error = json!({ "code": self.code, "message": self.text });
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        let mut message = json!({ "jsonrpc": "2.0", "error": error });
        // Without a request there is no id, rather than an empty one.
        if !self.id.is_null() {
            message["id"] = self.id.clone();
        }
        message
    }
}

impl Ask {
    /// Reads a message. `head` answers the headers by their names in lower case.
    pub fn read<'h>(head: impl Fn(&str) -> Option<&'h str>, body: &[u8]) -> Result<Said, Wrong> {
        let request = |text: &str| Wrong::new(400, code::REQUEST, text);
        let message: Value = serde_json::from_slice(body)
            .map_err(|_| Wrong::new(400, code::PARSE, "The body is no JSON."))?;
        let Value::Object(message) = message else {
            return Err(request("Send one request at a time."));
        };
        if message.get("jsonrpc") != Some(&json!("2.0")) {
            return Err(request("jsonrpc has to be \"2.0\"."));
        }
        let Some(method) = message.get("method") else {
            // Only the older versions answer this way.
            let is_answer = message.contains_key("result") || message.contains_key("error");
            let answer = is_answer.then(|| legacy::answer(&message));
            return answer.ok_or_else(|| request("There is no method."));
        };
        let method = method
            .as_str()
            .ok_or_else(|| request("method has to be a text."))?;
        let Some(id) = message.get("id") else {
            let params = message.get("params");
            let cancelled = params.filter(|_| method == "notifications/cancelled");
            let id = cancelled.and_then(|params| params.get("requestId"));
            return Ok(id.map_or(Said::Notice, |id| Said::Cancelled(id.clone())));
        };
        let is_id = id.is_string() || id.is_i64() || id.is_u64();
        if !is_id {
            return Err(request("id has to be a text or a whole number."));
        }
        let params = match message.get("params") {
            None => Map::new(),
            Some(Value::Object(params)) => params.clone(),
            Some(_) => {
                let text = "params has to be an object.";
                return Err(Wrong::new(400, code::PARAMS, text).of(id));
            }
        };
        let is_modern = modern::is_said(&params)
            || method != "initialize"
                && head("mcp-protocol-version").is_some_and(|said| !legacy::is_one(said));
        let read = if is_modern {
            modern::read(&head, method, &params)
        } else {
            legacy::read(&head, method, &params)
        };
        let read = read.map_err(|wrong| wrong.of(id))?;
        let era = if is_modern { Era::Modern } else { Era::Legacy };
        Ok(Said::Ask(Self {
            id: id.clone(),
            era,
            client: read.client,
            shows_questions: read.shows_questions,
            knows_tasks: read.knows_tasks,
            given: read.given,
            wish: read.wish,
        }))
    }

    /// An error that belongs to this request. A modern one gets the status, an older one 200, as
    /// its version demands for everything that was understood.
    pub fn wrong(&self, status: u16, code: i32, text: impl Into<String>) -> Wrong {
        let status = if self.era == Era::Modern { status } else { 200 };
        Wrong::new(status, code, text).of(&self.id)
    }

    /// The answer with this result. `ours` says who we are.
    pub fn result(&self, mut result: Map<String, Value>, ours: &Value) -> Value {
        if self.era == Era::Modern {
            modern::complete(&mut result, ours);
        }
        json!({ "jsonrpc": "2.0", "id": self.id, "result": result })
    }
}

/// `clientInfo` as one text.
fn client(info: Option<&Value>) -> Option<String> {
    let info = info?;
    let name = info.get("name")?.as_str()?;
    let version = info.get("version").and_then(Value::as_str);
    Some(
        format!("{name} {}", version.unwrap_or_default())
            .trim_end()
            .to_owned(),
    )
}

/// `tools/call`.
fn call(params: &Map<String, Value>) -> Result<Wish, Wrong> {
    let wrong = |text| Wrong::new(400, code::PARAMS, text);
    let name = params.get("name").and_then(Value::as_str);
    let name = name.ok_or_else(|| wrong("name has to be the name of a function."))?;
    let input = params.get("arguments").cloned().unwrap_or(json!({}));
    if !input.is_object() {
        return Err(wrong("arguments has to be an object."));
    }
    let name = name.to_owned();
    Ok(Wish::Call { name, input })
}

/// What all versions have. `None` for another method.
fn common(method: &str, params: &Map<String, Value>) -> Option<Result<Wish, Wrong>> {
    Some(match method {
        "tools/list" => list(Wish::List, params),
        "tools/call" => call(params),
        "resources/list" => list(Wish::Resources, params),
        "resources/templates/list" => list(Wish::Templates, params),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str);
            let uri = uri.map(|uri| Wish::Read(uri.to_owned()));
            uri.ok_or_else(|| Wrong::new(400, code::PARAMS, "uri has to be an address."))
        }
        "prompts/list" => list(Wish::Prompts, params),
        "prompts/get" => prompt(params),
        _ => return None,
    })
}

/// A list. Each comes in one piece, so nobody can have a mark to go on from.
fn list(wish: Wish, params: &Map<String, Value>) -> Result<Wish, Wrong> {
    if params.get("cursor").is_some_and(|cursor| !cursor.is_null()) {
        return Err(Wrong::new(400, code::PARAMS, "This cursor is unknown."));
    }
    Ok(wish)
}

/// `prompts/get`.
fn prompt(params: &Map<String, Value>) -> Result<Wish, Wrong> {
    let wrong = |text| Wrong::new(400, code::PARAMS, text);
    let name = params.get("name").and_then(Value::as_str);
    let name = name.ok_or_else(|| wrong("name has to be the name of a prompt."))?;
    let given = match params.get("arguments") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(given) => serde_json::from_value(given.clone())
            .map_err(|_| wrong("arguments has to be an object of texts."))?,
    };
    let name = name.to_owned();
    Ok(Wish::Prompt { name, given })
}

fn unknown(method: &str) -> Wrong {
    let method: String = method.chars().take(80).collect();
    Wrong::new(404, code::METHOD, format!("There is no method {method}."))
}

#[cfg(test)]
mod tests;
