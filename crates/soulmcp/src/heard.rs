//! What the server only says once, in events: that a backup runs, what became of a world that is being
//! unloaded, and whether a line of the console was sent from afar.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulkit_server::sdk::abi::events::command_sender;
use soulkit_server::sdk::event::{self, Event as _};
use soulkit_server::sdk::{Load, Mode, Priority, Result};

static BACKUP: AtomicBool = AtomicBool::new(false);
static IS_REMOTE: AtomicBool = AtomicBool::new(false);
static WORLDS: Mutex<BTreeMap<String, Unloading>> = Mutex::new(BTreeMap::new());

/// What the server has said when a world was about to be unloaded.
#[derive(Clone, Debug)]
pub struct Unloading {
    /// The name of its folder, as whoever made it has written it. With another one it cannot be
    /// loaded again before the server starts anew.
    pub folder: String,
    /// Whether another plugin has kept it.
    pub is_cancelled: bool,
}

fn worlds() -> MutexGuard<'static, BTreeMap<String, Unloading>> {
    WORLDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a backup runs. On the global owner nothing can start one meanwhile.
pub fn is_backup_running() -> bool {
    BACKUP.load(Ordering::Acquire)
}

/// Whether the line of the console that runs now came over RCON or the control socket, for a server
/// that does not say whether somebody has typed it. To be asked in the tick in which a command runs,
/// not later.
pub fn is_line_remote() -> bool {
    IS_REMOTE.load(Ordering::Acquire)
}

/// What was said about the world with this id when it was unloaded last.
pub fn unloading(id: &str) -> Option<Unloading> {
    worlds().get(id).cloned()
}

/// Forgets that the unloading of a world was cancelled, before it is asked for again.
pub fn ask_again(id: &str) {
    worlds().remove(id);
}

/// Listens from now on. In `load`.
pub fn listen<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Result<()> {
    // Last of all, since another plugin can still cancel it.
    let on = load.on::<event::ServerBackupStart>();
    on.priority(Priority::MONITOR).handle(|_, _, event| {
        if !event.is_cancelled() {
            BACKUP.store(true, Ordering::Release);
        }
        Ok(())
    })?;
    load.on::<event::ServerBackupFinish>().handle(|_, _, _| {
        BACKUP.store(false, Ordering::Release);
        Ok(())
    })?;
    // Of every line, right before it runs, on the thread that runs it.
    load.on::<event::ServerCommand>().handle(|_, _, event| {
        let is_remote = event.sender() != command_sender::CONSOLE || event.answer() != 0;
        IS_REMOTE.store(is_remote, Ordering::Release);
        Ok(())
    })?;
    let on = load.on::<event::WorldUnload>();
    on.priority(Priority::MONITOR).handle(|_, _, event| {
        let said = Unloading {
            folder: event.folder().to_owned(),
            is_cancelled: event.is_cancelled(),
        };
        worlds().insert(event.dimension().to_owned(), said);
        Ok(())
    })?;
    Ok(())
}
