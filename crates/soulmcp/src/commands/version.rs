use soulkit::message::Message;

use super::SOULMCP;
use crate::Command;

pub const COMMAND: Command = Command::new(&["version"], "soulmcp.version", |_, call| {
    let about = call.about();
    let line = Message::new("version.about").arg(about.version);
    Ok(line.arg(about.server).into())
})
.within(&SOULMCP)
.text("version");
