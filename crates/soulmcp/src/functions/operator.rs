//! What the server tells of its restarts, whoever has asked for them. The call that plans one
//! answers nothing, so this is how it is known what became of it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use soulkit_server::sdk::event::{ServerRestartCancel, ServerRestartSchedule};
use soulkit_server::sdk::{Load, Mode, Priority, Result, scheduler};
use soulmcp_core::gate::now;

use super::server::restart;

/// A restart that is to come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// How many were planned before.
    pub number: u64,
    /// When it is due, in seconds since 1970.
    pub due: u64,
}

#[derive(Debug)]
struct Known {
    plans: u64,
    plan: Option<Plan>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    plans: 0,
    plan: None,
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
    let schedule = load
        .on::<ServerRestartSchedule>()
        .priority(Priority::MONITOR);
    schedule.ignore_cancelled().handle(|_, _, event| {
        let mut known = known();
        known.plan = Some(Plan {
            number: known.plans,
            due: now() + u64::from(event.seconds()),
        });
        known.plans += 1;
        BELL.notify_all();
        drop(known);
        if !IS_OURS.swap(false, Ordering::AcqRel) {
            // It has taken the place of ours, if there was one. It touches a file.
            scheduler::run_async(restart::called_off)?;
        }
        Ok(())
    })?;
    load.on::<ServerRestartCancel>().handle(|_, _, _| {
        known().plan = None;
        BELL.notify_all();
        // It touches a file.
        scheduler::run_async(restart::called_off)?;
        Ok(())
    })?;
    Ok(())
}

/// The restart that is to come.
pub fn plan() -> Option<Plan> {
    known().plan.clone()
}

/// How many restarts were planned. The next one is ours: what is written down of it stays.
pub fn expect_plan() -> u64 {
    IS_OURS.store(true, Ordering::Release);
    known().plans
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
