use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::{Optional, Outcome, Required, Switch};
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{KeyName, SOULMCP, From, as_sender, refused};
use super::create::CLIENTS;
use super::{hand_over, name};
use soulmcp_core::gate::now;

use crate::state::{Client, new_secret};
use crate::{Command, SoulMcp};

const HOUR: u64 = 3600;

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        client: Option<Client> = Optional(CLIENTS),
        keep: bool = Switch('k'),
    }
}

pub const COMMAND: Command = Command::new(&["key renew"], "soulmcp.key.renew", |given, call| {
    let input = Input::read(given)?;
    let (state, from) = (Arc::clone(call.own()), From::of(call.caller()));
    Ok(Outcome::later(move |caller| {
        let (secret, hash) = new_secret().map_err(refused)?;
        let until = input.keep.then(|| now() + HOUR);
        let change = Change::Secret(hash, until);
        as_sender(caller, from, |by| state.core.change(&input.key, change, by)).map_err(refused)?;
        if !input.keep {
            state.gate.renewed(&state.core, state.as_ref(), &input.key);
        }
        let line = Message::new("key.renewed").arg(name(&state, &input.key));
        let client = input.client.unwrap_or(Client::Other);
        hand_over(&state, caller.sender(), client, (&input.key, &secret), vec![line])
    }))
})
.within(&SOULMCP)
.text("key.renew")
.takes(Input::PARAMS);
