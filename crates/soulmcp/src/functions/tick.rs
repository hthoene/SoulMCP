//! Looking at a world while it ticks, without holding it up.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use soulkit_server::sdk::{BlockPos, Ctx, Error, Owner, Result, World, WorldMut, raw, scheduler};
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

/// How many of us need the server awake.
static AWAKE: Mutex<u32> = Mutex::new(0);

/// Keeps an empty server from pausing: while it does, no world ticks, and none is loaded.
pub struct Awake;

impl Awake {
    pub fn hold() -> std::result::Result<Self, Stop> {
        let mut holds = AWAKE.lock().unwrap_or_else(PoisonError::into_inner);
        if *holds == 0 {
            raw::server::set_pause_allowed(false).map_err(failed)?;
        }
        *holds += 1;
        Ok(Self)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let mut holds = AWAKE.lock().unwrap_or_else(PoisonError::into_inner);
        *holds -= 1;
        if *holds == 0 {
            // It fails only while we are unloaded, which allows the pause too.
            let _ = raw::server::set_pause_allowed(true);
        }
    }
}

/// Runs something short between two ticks, where no world is loaded or unloaded and no backup
/// begins. It has either run when this returns, or it never does.
pub fn between_ticks<T: Send + 'static>(
    call: &Call<'_>,
    run: impl FnOnce() -> T + Send + 'static,
) -> std::result::Result<T, Stop> {
    let _awake = Awake::hold()?;
    let (sender, answer) = channel();
    let is_taken = Arc::new(AtomicBool::new(false));
    let taken = Arc::clone(&is_taken);
    let task = scheduler::run_on(Owner::Global, 0, move |_| {
        if !taken.swap(true, Ordering::AcqRel) {
            // Whoever waits does so until this is there.
            let _ = sender.send(run());
        }
        Ok(())
    });
    let task = task.map_err(failed)?;
    let end = Instant::now() + PATIENCE;
    loop {
        match answer.recv_timeout(Duration::from_millis(50)) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::refused("The server is stopping."));
            }
            Err(RecvTimeoutError::Timeout) => {
                let is_late = call.gate.is_over() || Instant::now() > end;
                if is_late && !is_taken.swap(true, Ordering::AcqRel) {
                    let _ = task.cancel();
                    let why = "The server has not come to it within 10 seconds: it hangs.";
                    return Err(Stop::Failed(why.to_owned()));
                }
            }
        }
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
    *next = paid(call, took);
    found.map_err(failed)
}

/// When the next look may begin after one that took so long.
fn paid(call: &Call<'_>, took: Duration) -> Option<Instant> {
    // What all agents together may take of a tick on average.
    let share = Duration::from_millis(call.settings().limits.tick_ms.into());
    let ticks = took.as_nanos().checked_div(share.as_nanos()).unwrap_or(0);
    let ticks = u32::try_from(ticks).unwrap_or(u32::MAX).min(100);
    (ticks > 0).then(|| Instant::now() + TICK * ticks)
}

/// Does something short in a chunk, which is loaded for it if nobody is near, but never made. It
/// has either run when this returns, or it never does.
pub fn in_chunk<T: Send + 'static>(
    call: &Call<'_>,
    world: World,
    at: BlockPos,
    run: impl FnOnce(&Ctx<'_>, &WorldMut<'_>) -> std::result::Result<T, Stop> + Send + 'static,
) -> std::result::Result<T, Stop> {
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = *next {
        thread::sleep(at.saturating_duration_since(Instant::now()));
    }
    let _awake = Awake::hold()?;
    let (sender, answer) = channel();
    let is_taken = Arc::new(AtomicBool::new(false));
    let taken = Arc::clone(&is_taken);
    let (x, z) = (at.x >> 4, at.z >> 4);
    let hold = world.hold_chunk(x, z, false, move |ctx| {
        if taken.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let start = Instant::now();
        let world = ctx.world(world.0);
        let done = match world.is_chunk_loaded(x, z) {
            Ok(true) => run(ctx, &world),
            Ok(false) => Err(Stop::refused(
                "Nobody has been there yet: the world has no blocks at this place.",
            )),
            Err(error) => Err(failed(error)),
        };
        // Whoever waits does so until this is there.
        let _ = sender.send((done, start.elapsed()));
        Ok(())
    });
    // It stays loaded until the end of this function.
    let _hold = hold.map_err(failed)?;
    let end = Instant::now() + PATIENCE;
    loop {
        match answer.recv_timeout(Duration::from_millis(50)) {
            Ok((done, took)) => {
                *next = paid(call, took);
                return done;
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::refused("The world is gone."));
            }
            Err(RecvTimeoutError::Timeout) => {
                let is_late = !call.is_wanted() || Instant::now() > end;
                if is_late && !is_taken.swap(true, Ordering::AcqRel) {
                    call.go_on()?;
                    let why = "The server has not loaded the place within 10 seconds.";
                    return Err(Stop::Failed(why.to_owned()));
                }
            }
        }
    }
}
