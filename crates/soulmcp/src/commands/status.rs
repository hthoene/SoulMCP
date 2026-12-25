use soulkit::message::Message;

use super::SOULMCP;
use crate::Command;

pub const COMMAND: Command = Command::new(&["status"], "soulmcp.status", |_, call| {
    let core = &call.own().core;
    let keys = core.keys();
    let awake = keys.iter().filter(|(_, key)| !key.is_paused).count();
    let functions = core.register().functions().len();
    let line = Message::new("state.keys");
    Ok(line.arg(keys.len()).arg(awake).arg(functions).into())
})
.within(&SOULMCP)
.text("state");
