//! SoulMCP: connects what decides (`soulmcp-core`) to a Soulshale server.
//!
//! One file per command below `commands`; what they share is in `state`.

#![deny(unsafe_code)]

mod commands;
mod connection;
mod foreign;
mod functions;
mod heard;
#[cfg(test)]
mod reference;
mod state;
mod visits;

use std::sync::Arc;

use soulkit::command::App;
use soulkit_server::sdk::{self, data_dir, prelude::*, warn};
use soulkit_server::{Act, Kit};
use soulmcp_core::packs::Trial;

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
        match Trial::recover(&data_dir()?) {
            Ok(None) => {}
            Ok(Some(what)) => warn!("{what}"),
            Err(error) => warn!("a data pack an agent was changing cannot be put back: {error}"),
        }
        let (state, problems) = State::open(&data_dir()?);
        let state = Arc::new(state);
        let own = Arc::clone(&state);
        let kit = Kit::new("soulmcp", commands::ALL, move |_| Arc::clone(&own));
        kit.log(&problems);
        kit.load(load)?;
        let own = Arc::clone(&state);
        let foreign = Foreign::new(move || own.plugins_changed());
        foreign.listen(load)?;
        heard::listen(load)?;
        functions::plugins::begin();
        functions::operator::listen(load)?;
        functions::datapacks::reload::listen(load)?;
        functions::chat::listen(load)?;
        functions::happening::listen(load, &state)?;
        visits::listen(load, &state)?;
        state.connect(foreign.clone(), Arc::clone(kit.texts()));
        Ok(Self { state, foreign })
    }

    fn enable(&self, ctx: &Ctx<'_>) -> Result<()> {
        self.foreign.look(ctx);
        let state = Arc::clone(&self.state);
        if connection::is_stopped(&state) {
            state.gate.set_over(&state.core, true);
            warn!("the emergency stop is on, so no agent can do anything: /soulmcp start");
        }
        let tick = sdk::server::stats()?.tick;
        scheduler::run_async(move || {
            functions::server::restart::begin(tick);
            // Before anybody can ask for them.
            state.take_offers();
            state.connection.update(&state);
            state.tidy_undos();
        })?;
        Ok(())
    }

    fn disable(&self, _: &Ctx<'_>) -> Result<()> {
        self.state.close();
        Ok(())
    }
}

sdk::export_plugin!(concurrent SoulMcpPlugin);
