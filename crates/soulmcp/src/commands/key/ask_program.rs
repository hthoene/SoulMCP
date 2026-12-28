use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::Choice;
use soulkit::command::{Outcome, Required};
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{From, KeyName, SOULMCP, as_sender, refused};
use super::name;
use super::unlock::note;
use crate::state::State;
use crate::{Command, SoulMcp};

const NODE: &str = "soulmcp.key.ask-program";

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        on: bool = Required(Choice(&[(&["on"], true), (&["off"], false)])),
    }
}

/// What it means that the program of a key is asked, and whether it can be.
pub(super) fn meaning(state: &State, id: &str) -> Vec<Message> {
    let mut lines = vec![Message::new("key.asks-program").arg(name(state, id))];
    let usage = state.gate.usage(id);
    if usage.shows_questions() == Some(false) {
        let client = usage.client().unwrap_or_else(|| "–".to_owned());
        lines.push(Message::new("key.program-shows-none").arg(client));
    }
    lines
}

pub const COMMAND: Command = Command::new(&["key ask-program"], NODE, |given, call| {
    let Input { key: id, on } = Input::read(given)?;
    let (state, from) = (Arc::clone(call.own()), From::of(call.caller()));
    Ok(Outcome::later(move |caller| {
        let change = Change::AskProgram(on);
        as_sender(caller, from, |by| state.core.change(&id, change, by)).map_err(refused)?;
        let what = if on { "on" } else { "off" };
        note(&state, caller, from, &id, ("key.ask-program", what));
        if on {
            return Ok(meaning(&state, &id).into());
        }
        Ok(Message::new("key.asks-no-program").arg(name(&state, &id)).into())
    }))
})
.within(&SOULMCP)
.text("key.ask-program")
.takes(Input::PARAMS);
