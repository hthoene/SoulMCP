//! What the server tells of its backups and restarts, whoever has asked for them. The calls that
//! begin one answer nothing, so this is how it is known what became of them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use soulkit_server::sdk::event::{
    ServerBackupFinish, ServerBackupStart, ServerRestartCancel, ServerRestartSchedule,
};
use soulkit_server::sdk::server::planned_restart;
use soulkit_server::sdk::{Load, Mode, Priority, Result, scheduler};
use soulmcp_core::gate::now;

use super::happening;
use super::server::restart;

/// A backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// How many there were before, since the plugin was loaded.
    pub number: u64,
    /// When it began.
    pub begun: Instant,
    /// How far it is.
    pub state: State,
}

/// How far a backup is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The worlds are saved and copied.
    Runs,
    /// It is in this file.
    Done(String),
    /// There is none, for this reason.
    Failed(String),
}

/// A restart that is to come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// How many were planned since the plugin was loaded, this one included.
    pub number: u64,
    /// When it is due, in seconds since 1970.
    pub due: u64,
    /// The reason players read; empty for none.
    pub reason: String,
    /// Whether the server stops for it already, which nobody can call off.
    pub runs: bool,
}

#[derive(Debug)]
struct Known {
    backups: u64,
    backup: Option<Backup>,
    plans: u64,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    backups: 0,
    backup: None,
    plans: 0,
});
/// Rings with each change.
static BELL: Condvar = Condvar::new();
/// Whether the next restart that is planned is one an agent has asked for.
static IS_OURS: AtomicBool = AtomicBool::new(false);

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears of them from now on. In `load`.
pub fn listen<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Result<()> {
    // Another plugin may still say no before the last one hears of it.
    let start = load.on::<ServerBackupStart>().priority(Priority::MONITOR);
    start.ignore_cancelled().handle(|_, _, _| {
        let mut known = known();
        known.backup = Some(Backup {
            number: known.backups,
            begun: Instant::now(),
            state: State::Runs,
        });
        known.backups += 1;
        BELL.notify_all();
        Ok(())
    })?;
    load.on::<ServerBackupFinish>().handle(|_, _, event| {
        let state = if event.ok() {
            State::Done(event.path().to_owned())
        } else {
            State::Failed(event.reason().to_owned())
        };
        if let Some(backup) = &mut known().backup {
            backup.state = state;
        }
        BELL.notify_all();
        happening::backup(event.ok());
        Ok(())
    })?;
    let schedule = load
        .on::<ServerRestartSchedule>()
        .priority(Priority::MONITOR);
    schedule.ignore_cancelled().handle(|_, _, event| {
        let mut known = known();
        let due = now() + u64::from(event.seconds());
        known.plans += 1;
        BELL.notify_all();
        drop(known);
        happening::restart(Some(due));
        if !IS_OURS.swap(false, Ordering::AcqRel) {
            // It has taken the place of ours, if there was one. It touches a file.
            scheduler::run_async(restart::called_off)?;
        }
        Ok(())
    })?;
    load.on::<ServerRestartCancel>().handle(|_, _, _| {
        BELL.notify_all();
        happening::restart(None);
        // It touches a file.
        scheduler::run_async(restart::called_off)?;
        Ok(())
    })?;
    Ok(())
}

/// The last backup.
pub fn backup() -> Option<Backup> {
    known().backup.clone()
}

/// How many backups have begun.
pub fn backups() -> u64 {
    known().backups
}

/// The restart that is to come, by whomever and also from before the plugin was loaded.
pub fn plan() -> Result<Option<Plan>> {
    // Asked before: one that takes its place meanwhile has another number, so that nobody agrees to
    // one they have not read of.
    let number = plans();
    let plan = planned_restart()?.map(|plan| Plan {
        number,
        due: now() + plan.left.as_secs(),
        reason: plan.reason,
        runs: plan.running,
    });
    Ok(plan)
}

/// How many restarts were planned.
pub fn plans() -> u64 {
    known().plans
}

/// The next restart that is planned is ours: what is written down of it stays.
pub fn expect_plan() {
    IS_OURS.store(true, Ordering::Release);
}

/// Waits until this answers something, but not longer than `time`. It is asked at each change.
pub fn wait<T>(time: Duration, is_so: impl Fn() -> Option<T>) -> Option<T> {
    let end = Instant::now() + time;
    loop {
        // Looked at before the lock is taken, and never slept long, so that no change is missed for
        // more than a moment.
        if let Some(found) = is_so() {
            return Some(found);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let left = left.min(Duration::from_millis(250));
        drop(BELL.wait_timeout(known(), left));
    }
}
