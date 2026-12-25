//! Looking at a world while it ticks, without holding it up.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use soulkit_server::sdk::{Ctx, Error, Owner, Result, World, WorldMut, raw, scheduler};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

const TICK: Duration = Duration::from_millis(50);
/// How long an answer of the server may take. A tick that hangs must not hold agents for ever.
const PATIENCE: Duration = Duration::from_secs(10);

/// When the next look may begin: one that took longer than its share is paid for with ticks in
/// which there is none. Whoever holds it looks alone.
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

/// What the server has said instead of an answer.
#[allow(clippy::needless_pass_by_value, reason = "`map_err` gives it away")]
pub fn failed(error: Error) -> Stop {
    Stop::Failed(format!("The server says: {error}."))
}

/// Keeps an empty server from pausing: while it does, no world ticks.
struct Awake;

impl Awake {
    fn hold() -> std::result::Result<Self, Stop> {
        raw::server::set_pause_allowed(false).map_err(failed)?;
        Ok(Self)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // It fails only while we are unloaded, which allows the pause too.
        let _ = raw::server::set_pause_allowed(true);
    }
}

/// Runs a short look at a world in one of its next ticks, and waits for what it copies. Making
/// something of it belongs outside.
pub fn look<T: Send + 'static>(
    call: &Call<'_>,
    world: World,
    look: impl FnOnce(&Ctx<'_>, &WorldMut<'_>) -> Result<T> + Send + 'static,
) -> std::result::Result<T, Stop> {
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = *next {
        thread::sleep(at.saturating_duration_since(Instant::now()));
    }
    let _awake = Awake::hold()?;
    let (sender, answer) = channel();
    let task = scheduler::run_on(Owner::World(world.0), 0, move |ctx| {
        let start = Instant::now();
        let found = look(ctx, &ctx.world(world.0));
        // Nobody waits any more if this fails.
        let _ = sender.send((found, start.elapsed()));
        Ok(())
    });
    let task = task.map_err(failed)?;
    let end = Instant::now() + PATIENCE;
    let (found, took) = loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(found) => break found,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::refused("The world is gone."));
            }
            Err(RecvTimeoutError::Timeout) if !call.is_wanted() || Instant::now() > end => {
                let _ = task.cancel();
                call.go_on()?;
                let why = "The server has not answered within 10 seconds: it hangs.";
                return Err(Stop::Failed(why.to_owned()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    // What all agents together may take of a tick on average.
    let share = Duration::from_millis(call.settings().limits.tick_ms.into());
    let ticks = took.as_nanos().checked_div(share.as_nanos()).unwrap_or(0);
    let ticks = u32::try_from(ticks).unwrap_or(u32::MAX).min(100);
    *next = (ticks > 0).then(|| Instant::now() + TICK * ticks);
    found.map_err(failed)
}
