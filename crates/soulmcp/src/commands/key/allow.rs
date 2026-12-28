use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};
use soulmcp_core::commands::{COMMAND as RUN, OPERATOR, PERMISSION};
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

/// What somebody should know who gives such a right.
fn warning(right: &Entry, is_free: bool) -> Option<&'static str> {
    let right = right.whole();
    if right.strip_prefix(PERMISSION) == Some(OPERATOR) {
        return Some("key.allowed-operator");
    }
    let is_group = right.starts_with(RUN) && right.ends_with('*');
    is_group.then_some(if is_free { "key.allowed-free" } else { "key.allowed-but-off" })
}

pub const COMMAND: Command = Command::new(&["key allow"], "soulmcp.key.allow", |given, call| {
    let input = Input::read(given)?;
    let right = input.right.to_string();
    let warning = warning(&input.right, call.own().core.settings.get().commands.free);
    Ok(change(call, input.key, Change::Right(input.right), move |name| {
        let mut lines = vec![Message::new("key.allowed").arg(name).arg(right)];
        lines.extend(warning.map(|text| Message::new(text).tone(Tone::Error)));
        lines
    }))
})
.within(&SOULMCP)
.text("key.allow")
.takes(Input::PARAMS);
