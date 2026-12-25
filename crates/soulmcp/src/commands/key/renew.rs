use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::{Optional, Outcome, Required, Switch};
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{KeyName, SOULMCP, as_sender, refused};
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
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |caller| {
        let (secret, hash) = new_secret().map_err(refused)?;
        let until = input.keep.then(|| now() + HOUR);
        let change = Change::Secret(hash, until);
        as_sender(caller, |by| state.core.change(&input.key, change, by)).map_err(refused)?;
        if !input.keep {
            // Whoever had the old secret may have asked for what was agreed to.
            state.gate.usage(&input.key).agree_no_more();
        }
        let line = Message::new("key.renewed").arg(name(&state, &input.key));
        let client = input.client.unwrap_or(Client::Other);
        hand_over(&state, caller.sender(), client, (&input.key, &secret), line)
    }))
})
.within(&SOULMCP)
.text("key.renew")
.takes(Input::PARAMS);
