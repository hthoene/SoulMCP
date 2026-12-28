use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::{Choice, Word};
use soulkit::command::{Optional, Outcome, Required};
use soulkit::message::Message;

use super::super::{LevelName, SOULMCP, From, as_sender, refused};
use super::unlock::{names, note};
use super::{hand_over, name};
use soulmcp_core::gate::now;
use soulmcp_core::lock::{About, LOCKS};

use crate::state::{Client, new_secret};
use crate::{Command, SoulMcp};

pub(super) const CLIENTS: Choice<Client> = Choice(&[
    (&["claude"], Client::Claude),
    (&["codex"], Client::Codex),
    (&["other"], Client::Other),
]);

const UNLOCKED: Choice<()> = Choice(&[(&["unlocked"], ())]);

arguments! {
    struct Input for SoulMcp {
        name: String = Required(Word),
        level: String = Required(LevelName),
        client: Option<Client> = Optional(CLIENTS),
        unlocked: Option<()> = Optional(UNLOCKED),
    }
}

pub const COMMAND: Command = Command::new(&["key create"], "soulmcp.key.create", |given, call| {
    let input = Input::read(given)?;
    let (state, from) = (Arc::clone(call.own()), From::of(call.caller()));
    Ok(Outcome::later(move |caller| {
        let (secret, hash) = new_secret().map_err(refused)?;
        let lifted: &[About] = if input.unlocked.is_some() { LOCKS } else { &[] };
        let locks = lifted.iter().map(|about| about.lock).collect();
        let id = as_sender(caller, from, |by| {
            let (name, level) = (&input.name, &input.level);
            state.core.create_lifted(name, level, locks, (hash, now()), by)
        });
        let id = id.map_err(refused)?;
        if !lifted.is_empty() {
            note(&state, caller, from, &id, ("key.create", &names(lifted.iter())));
        }
        state.connection.update(&state);
        let functions = state.core.view(&id).map_or(0, |view| view.functions().count());
        let line = Message::new("key.created");
        let line = line.arg(name(&state, &id)).arg(functions);
        let client = input.client.unwrap_or(Client::Other);
        let about = |about| super::unlock::lifted(about, name(&state, &id));
        let lines = [line].into_iter().chain(lifted.iter().map(about)).collect();
        hand_over(&state, caller.sender(), client, (&id, &secret), lines)
    }))
})
.within(&SOULMCP)
.text("key.create")
.takes(Input::PARAMS);
