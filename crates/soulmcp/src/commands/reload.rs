use std::sync::Arc;

use soulkit::command::Outcome;
use soulkit::config;

use super::SOULMCP;
use crate::Command;

pub const COMMAND: Command = Command::new(&["reload"], "soulmcp.reload", |_, call| {
    let state = Arc::clone(call.own());
    Ok(Outcome::later(move |caller| {
        let problems = state.core.reload();
        state.use_look();
        state.connection.update(&state);
        Ok(config::reloaded(&problems, &caller.reload_texts()).into())
    }))
})
.within(&SOULMCP)
.text("reload");
