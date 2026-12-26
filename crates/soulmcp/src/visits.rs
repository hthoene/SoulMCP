//! What ends when a player leaves: an agent builds on their behalf only while they are there.

use std::sync::Arc;

use soulkit_server::sdk::event::PlayerLeave;
use soulkit_server::sdk::{Load, Mode, Result, scheduler};

use crate::state::State;

/// Listens from now on. In `load`.
pub fn listen<P: Send + 'static, M: Mode<P>>(
    load: &mut Load<P, M>,
    state: &Arc<State>,
) -> Result<()> {
    let state = Arc::clone(state);
    load.on::<PlayerLeave>().handle(move |_, _, event| {
        let ended = state.gate.trusts.left(event.player().to_u128());
        if ended.is_empty() {
            return Ok(());
        }
        // The log is a file, and this is a tick.
        let state = Arc::clone(&state);
        scheduler::run_async(move || {
            for (key, player) in ended {
                state.note_trust(&key, false, &player.name, &player.name);
            }
        })
        .map(|_| ())
    })?;
    Ok(())
}
