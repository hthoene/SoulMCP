use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;
use soulmcp_core::core::Change;
use soulmcp_core::lock::About;

use super::super::{KeyName, SOULMCP};
use super::unlock::{Locks, names, turn};
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        lock: Vec<&'static About> = Required(Locks),
    }
}

pub const COMMAND: Command = Command::new(&["key lock"], "soulmcp.key.lock", |given, call| {
    let input = Input::read(given)?;
    let turned = ("key.lock", Change::PutBack as fn(_) -> _);
    Ok(turn(call, input.key, input.lock, turned, |locks, name| {
        let names = names(locks.iter().copied());
        vec![Message::new("key.locked").arg(name.clone()).arg(names)]
    }))
})
.within(&SOULMCP)
.text("key.lock")
.takes(Input::PARAMS);
