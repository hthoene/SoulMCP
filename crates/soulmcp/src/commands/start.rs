use std::sync::Arc;

use soulkit::command::Outcome;
use soulkit::message::Message;

use super::SOULMCP;
use super::status::listening;
use crate::Command;
use crate::connection::keep_stop;

pub const COMMAND: Command = Command::new(&["start"], "soulmcp.start", |_, call| {
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |_| {
        let failed = |error: std::io::Error| Message::new("start.failed").arg(error.to_string());
        keep_stop(&state, false).map_err(failed)?;
        state.gate.set_over(&state.core, false);
        state.connection.update(&state);
        Ok(listening(&state).into())
    }))
})
.within(&SOULMCP)
.text("start");
