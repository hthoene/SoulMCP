//! `/soulmcp key …`: the keys of agents.

use std::sync::Arc;

use soulkit::command::Sender;
use soulkit::command::{Answer, Call, Outcome};
use soulkit::message::{Click, Message, Tone};
use soulkit_server::act;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::warn;
use soulmcp_core::core::Change;

use super::{From, as_sender, refused};
use crate::state::{Client, State, whole_key};
use crate::{Command, SoulMcp};

soulkit::area! {
    Command: allow, area, ask_program, confirm, create, deny, level, limit, list, lock, pause, remove, renew, reset, resume,
    rights, unlock, view
}

/// Ticks until the file with a new key is deleted: 10 minutes.
const FORGET_TICKS: u64 = 10 * 60 * 20;

/// Changes a key off the tick, since the file is written, and answers with a text about the key.
fn change<T: Into<Outcome<SoulMcp>>>(
    call: &Call<'_, SoulMcp>,
    id: String,
    change: Change,
    done: impl FnOnce(Message) -> T + Send + 'static,
) -> Outcome<SoulMcp> {
    let (state, from) = (Arc::clone(call.own()), From::of(call.caller()));
    Outcome::later(move |caller| {
        let changed = as_sender(caller, from, |by| state.core.change(&id, change, by));
        changed.map_err(refused)?;
        state.connection.update(&state);
        Ok(done(name(&state, &id)).into())
    })
}

/// The name of a key.
pub(super) fn name(state: &State, id: &str) -> Message {
    let keys = state.core.keys();
    let name = keys.get(id).map_or(id, |key| key.name.as_str());
    Message::text(name).tone(Tone::Accent)
}

/// Hands a whole key over, once: a player copies it with a click, and the console finds it in a
/// file, because what it shows is written into the log. `lines` say what has happened.
fn hand_over(
    state: &Arc<State>,
    sender: Sender,
    client: Client,
    (id, secret): (&str, &str),
    mut lines: Vec<Message>,
) -> Answer<SoulMcp> {
    let text = state.line(client, &whole_key(id, secret));
    if let Sender::Player(_) = sender {
        let copy = Message::new("key.copy").tone(Tone::Command);
        // Pointing at it must not show the key either.
        let copy = copy
            .click(Click::Copy(text))
            .hover(Message::new("key.copy-once"));
        lines.push(copy);
        return Ok(lines.into());
    }
    state.write_new_key(&text).map_err(|error| {
        let failed = Message::new("key.not-handed-over");
        failed.arg(error.to_string())
    })?;
    let state = Arc::clone(state);
    lines.push(Message::new("key.in-file"));
    Ok(act(move |_| {
        scheduler::run_on(Owner::Background, FORGET_TICKS, move |_| {
            if let Err(error) = state.forget_new_key()
                && error.kind() != std::io::ErrorKind::NotFound
            {
                warn!("the file with the new key cannot be deleted: {error}");
            }
            Ok(())
        })?;
        Ok(lines)
    }))
}
