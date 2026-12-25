use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;
use soulmcp_core::core::Change;

use super::super::{KeyName, LevelName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        level: String = Required(LevelName),
    }
}

pub const COMMAND: Command = Command::new(&["key level"], "soulmcp.key.level", |given, call| {
    let input = Input::read(given)?;
    let level = input.level.clone();
    Ok(change(call, input.key, Change::Level(input.level), move |name| {
        Message::new("key.has-level").arg(name).arg(level)
    }))
})
.within(&SOULMCP)
.text("key.level")
.takes(Input::PARAMS);
