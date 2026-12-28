//! What the server only says once, in events: that a backup runs, that a lag measurement has ended, and
//! what became of a world that is being unloaded.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use soulkit_server::sdk::event::{self, Event as _};
use soulkit_server::sdk::server::report_kind;
use soulkit_server::sdk::{Load, Mode, Priority, Result};

static BACKUP: AtomicBool = AtomicBool::new(false);
/// The number of the last lag measurement that has ended. The server counts them up from 1.
static MEASURED: AtomicU64 = AtomicU64::new(0);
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

/// Whether the lag measurement with this number has ended.
pub fn has_measured(number: u64) -> bool {
    MEASURED.load(Ordering::Acquire) >= number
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
    load.on::<event::ReportFinish>().handle(|_, _, event| {
        if event.kind() == report_kind::LAG {
            MEASURED.fetch_max(event.number(), Ordering::AcqRel);
        }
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
