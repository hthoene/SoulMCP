use std::sync::Arc;

use soulkit::command::Outcome;
use soulkit::message::Message;

use super::SOULMCP;
use crate::Command;
use crate::connection::keep_stop;

pub const COMMAND: Command = Command::new(&["stop"], "soulmcp.stop", |_, call| {
    let state = Arc::clone(call.own());
    // At once; what takes a moment comes after it.
    state.gate.set_over(&state.core, true);
    Ok(Outcome::later(move |_| {
        let kept = keep_stop(&state, true);
        state.connection.update(&state);
        let mut lines = vec![Message::new("stop.done")];
        if let Err(error) = kept {
            lines.push(Message::new("stop.not-kept").arg(error.to_string()));
        }
        Ok(lines.into())
    }))
})
.within(&SOULMCP)
.text("stop");
