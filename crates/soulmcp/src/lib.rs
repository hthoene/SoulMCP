//! SoulMCP: connects what decides (`soulmcp-core`) to a Soulshale server.
//!
//! One file per command below `commands`; what they share is in `state`.

#![forbid(unsafe_code)]

mod commands;
mod foreign;
#[cfg(test)]
mod reference;
mod state;

use std::sync::Arc;

use soulkit::command::App;
use soulkit_server::sdk::{self, data_dir, prelude::*};
use soulkit_server::{Act, Kit};

use crate::foreign::Foreign;
use crate::state::State;

/// What the library has to know about the plugin.
#[derive(Debug)]
pub struct SoulMcp;

impl App for SoulMcp {
    type Own = Arc<State>;
    type Effect = Act;
}

/// A command of this plugin.
pub type Command = soulkit::command::Command<SoulMcp>;

struct SoulMcpPlugin {
    state: Arc<State>,
    foreign: Foreign,
}

impl ConcurrentPlugin for SoulMcpPlugin {
    fn load(load: &mut Load<Self, sdk::Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new("soulmcp", commands::ALL, move |_| Arc::clone(&own));
        kit.log(&problems);
        kit.load(load)?;
        let own = Arc::clone(&state);
        let foreign = Foreign::new(move |others| own.offer(others));
        foreign.listen(load)?;
        Ok(Self { state, foreign })
    }

    fn enable(&self, ctx: &Ctx<'_>) -> Result<()> {
        self.foreign.look(ctx);
        Ok(())
    }

    fn disable(&self, _: &Ctx<'_>) -> Result<()> {
        self.foreign.close();
        self.state.close();
        Ok(())
    }
}

sdk::export_plugin!(concurrent SoulMcpPlugin);
