use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;
use soulmcp_core::core::Change;
use soulmcp_core::node::Entry;

use super::super::{KeyName, Node, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        right: Entry = Required(Node),
    }
}

pub const COMMAND: Command = Command::new(&["key deny"], "soulmcp.key.deny", |given, call| {
    let input = Input::read(given)?;
    let right = input.right.to_string();
    Ok(change(call, input.key, Change::Right(input.right.denying()), move |name| {
        Message::new("key.denied").arg(name).arg(right)
    }))
})
.within(&SOULMCP)
.text("key.deny")
.takes(Input::PARAMS);
