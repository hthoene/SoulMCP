use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::{Optional, Outcome, Setting};
use soulkit::message::Message;
use soulmcp_core::gate::now;
use soulmcp_core::hide::plain;
use soulmcp_core::time;

use super::{KeyName, SOULMCP};
use crate::{Command, SoulMcp};

/// Calls that are shown at most. The files have all.
const MOST: usize = 500;

arguments! {
    struct Input for SoulMcp {
        key: Option<String> = Optional(KeyName),
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::new(&["log"], "soulmcp.log", |given, call| {
    let input = Input::read(given)?;
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |_| {
        let keys = state.core.keys();
        let name = input.key.as_deref().and_then(|id| keys.get(id));
        let name = name.map(|key| key.name.as_str());
        let calls = state.gate.journal.last(name, MOST);
        if calls.is_empty() {
            return Ok(Message::new("calls.empty").into());
        }
        let title = match name {
            Some(name) => Message::new("calls.title-of").arg(name),
            None => Message::new("calls.title"),
        };
        let again = format!("/soulmcp log {}", name.unwrap_or_default());
        let now = now();
        let lines = page(title, &calls, input.page, again.trim_end(), |call| {
            let part = |name: &str| call.get(name).and_then(|part| part.as_str()).map(plain);
            let at = part("time").and_then(|at| time::parse(&at)).unwrap_or(now);
            let line = Message::new("calls.line").arg((now.saturating_sub(at)) / 60);
            let line = line.arg(part("key").unwrap_or_default());
            let line = line.arg(part("function").unwrap_or_default());
            let line = line.arg(part("what").unwrap_or_default());
            let input = call.get("input").map(|input| plain(&input.to_string()));
            line.hover(Message::text(part("why").or(input).unwrap_or_default()))
        })?;
        Ok(lines.into())
    }))
})
.within(&SOULMCP)
.text("calls")
.takes(Input::PARAMS);
