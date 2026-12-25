use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::Choice;
use soulkit::command::{Optional, Outcome, Required};
use soulkit::files::Problem;
use soulkit::message::Message;

use super::{PluginId, SOULMCP};
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        plugin: String = Required(PluginId),
        answer: Option<bool> = Optional(Choice(&[(&["yes"], true), (&["no"], false)])),
    }
}

pub const COMMAND: Command = Command::new(
    &["allow-plugin"],
    "soulmcp.functions.change",
    |given, call| {
        let Input { plugin, answer } = Input::read(given)?;
        let (state, is_allowed) = (Arc::clone(call.own()), answer.unwrap_or(true));
        Ok(Outcome::later(move |_| {
            let problems = state.core.allow_plugin(&plugin, is_allowed);
            let said = if is_allowed {
                Message::new("function.plugin-counts").arg(plugin)
            } else {
                Message::new("function.plugin-off").arg(plugin)
            };
            let problems: Vec<_> = problems.iter().map(Problem::message).collect();
            Ok(if problems.is_empty() { vec![said] } else { problems }.into())
        }))
    },
)
.within(&SOULMCP)
.text("function.plugin")
.takes(Input::PARAMS);
