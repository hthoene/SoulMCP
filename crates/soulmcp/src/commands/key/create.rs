use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::{Choice, Word};
use soulkit::command::{Optional, Outcome, Required};
use soulkit::message::Message;

use super::super::{LevelName, SOULMCP, as_sender, refused};
use super::{hand_over, name};
use soulmcp_core::gate::now;

use crate::state::{Client, new_secret};
use crate::{Command, SoulMcp};

pub(super) const CLIENTS: Choice<Client> = Choice(&[
    (&["claude"], Client::Claude),
    (&["codex"], Client::Codex),
    (&["other"], Client::Other),
]);

arguments! {
    struct Input for SoulMcp {
        name: String = Required(Word),
        level: String = Required(LevelName),
        client: Option<Client> = Optional(CLIENTS),
    }
}

pub const COMMAND: Command = Command::new(&["key create"], "soulmcp.key.create", |given, call| {
    let input = Input::read(given)?;
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |caller| {
        let (secret, hash) = new_secret().map_err(refused)?;
        let id = as_sender(caller, |by| {
            state.core.create(&input.name, &input.level, hash, now(), by)
        });
        let id = id.map_err(refused)?;
        state.connection.update(&state);
        let functions = state.core.view(&id).map_or(0, |view| view.functions().count());
        let line = Message::new("key.created");
        let line = line.arg(name(&state, &id)).arg(functions);
        let client = input.client.unwrap_or(Client::Other);
        hand_over(&state, caller.sender(), client, (&id, &secret), line)
    }))
})
.within(&SOULMCP)
.text("key.create")
.takes(Input::PARAMS);
