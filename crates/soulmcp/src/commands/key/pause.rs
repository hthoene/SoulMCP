use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{KeyName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
    }
}

pub const COMMAND: Command = Command::new(&["key pause"], "soulmcp.key.pause", |given, call| {
    let key = Input::read(given)?.key;
    Ok(change(call, key, Change::Pause, |name| Message::new("key.paused").arg(name)))
})
.within(&SOULMCP)
.text("key.pause")
.takes(Input::PARAMS);
