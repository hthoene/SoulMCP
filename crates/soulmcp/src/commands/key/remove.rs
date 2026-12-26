use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::{Outcome, Required};
use soulkit::message::Message;

use super::super::{KeyName, SOULMCP, refused};
use super::name;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
    }
}

pub const COMMAND: Command = Command::new(&["key remove"], "soulmcp.key.remove", |given, call| {
    let key = Input::read(given)?.key;
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |_| {
        let name = name(&state, &key);
        state.core.remove(&key).map_err(refused)?;
        state.gate.trusts.end(&key, None);
        state.connection.update(&state);
        Ok(Message::new("key.removed").arg(name).into())
    }))
})
.within(&SOULMCP)
.text("key.remove")
.takes(Input::PARAMS);
