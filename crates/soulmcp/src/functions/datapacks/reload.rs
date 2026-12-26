//! Loads the data packs anew and hears how that ends.
//!
//! The server has no call for it, so it is the command, and that says only that it begins: what comes
//! of it is an event, or a message that comes later. What of a pack was left out stands in the log.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use soulkit_server::sdk::abi::log_level;
use soulkit_server::sdk::event::{ResourcesReloaded, ServerLog};
use soulkit_server::sdk::slots::Permission;
use soulkit_server::sdk::{Load, Mode, Result as Done, Subscription, Text, World, raw, warn};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::command::program;
use super::super::tick::failed;
use super::super::worlds::extra::MAIN;

/// How long the server may take. With many packs it needs some seconds.
const PATIENCE: Duration = Duration::from_secs(300);
/// How long its last lines may take to come here.
const LINES: Duration = Duration::from_millis(400);
/// Lines that are kept.
const MOST_LINES: usize = 200;
/// Letters of what the server says is wrong.
const MOST_LETTERS: usize = 700;

/// How often packs were loaded anew.
static RELOADS: AtomicU64 = AtomicU64::new(0);
/// What the log has said of problems since somebody listens.
static LINES_HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LOG: Mutex<Option<Subscription>> = Mutex::new(None);
/// Whoever changes packs does so alone.
static BUSY: Mutex<()> = Mutex::new(());

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears of reloads from now on. In `load`.
pub fn listen<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Done<()> {
    load.on::<ResourcesReloaded>().handle(|_, _, _| {
        RELOADS.fetch_add(1, Relaxed);
        Ok(())
    })?;
    // The server copies no line while this rests.
    let log = load.on::<ServerLog>().rested().handle(|_, _, event| {
        let mut heard = locked(&LINES_HEARD);
        for line in event.lines() {
            if line.level() <= log_level::WARN && heard.len() < MOST_LINES {
                heard.push(line.text().to_owned());
            }
        }
        Ok(())
    })?;
    *locked(&LOG) = Some(log);
    Ok(())
}

/// Takes the right to change packs, which only one has at a time.
pub fn alone() -> Result<MutexGuard<'static, ()>, Stop> {
    match BUSY.try_lock() {
        Ok(alone) => Ok(alone),
        Err(TryLockError::Poisoned(alone)) => Ok(alone.into_inner()),
        Err(TryLockError::WouldBlock) => Err(Stop::refused(
            "Another data pack is being changed. Try again when that is done.",
        )),
    }
}

/// Listens to the log as long as it is there.
struct Listens;

impl Listens {
    fn begin() -> Self {
        locked(&LINES_HEARD).clear();
        Self::set(true);
        Self
    }

    fn set(listens: bool) {
        if let Some(log) = &*locked(&LOG)
            && let Err(error) = log.set_armed(listens)
        {
            warn!("the log cannot be followed: {error}");
        }
    }
}

impl Drop for Listens {
    fn drop(&mut self) {
        Self::set(false);
    }
}

/// How a reload has ended.
#[derive(Debug)]
pub enum End {
    /// The packs count as they are now, except for what these lines tell.
    Counts(Vec<String>),
    /// The server could not read them, and goes on with what it had. The lines say why.
    Fails(String),
    /// Nobody knows.
    Unclear(&'static str),
}

/// The lines as the agent may read them.
fn told(call: &Call<'_>, lines: &[String]) -> String {
    let lines = lines.iter().map(|line| call.view.hide().text(line));
    hide::line(&lines.collect::<Vec<_>>().join(" "), MOST_LETTERS)
}

/// Runs one of the commands that load the packs anew, and waits until they are. Whether the caller
/// may do that is settled by now. It is not given up when nobody waits any more: what has begun has to
/// be known.
pub fn run(call: &Call<'_>, line: &str) -> Result<End, Stop> {
    let world = World::find(MAIN).map_err(failed)?;
    let listens = Listens::begin();
    let before = RELOADS.load(Relaxed);
    let holds = |node: &str| match node {
        "minecraft.command.reload" | "minecraft.command.datapack" => Permission::Allow,
        _ => Permission::Deny,
    };
    let ended = program::begin(call, world, line, 2, holds)?;
    if !ended.ran.is_understood || ended.ran.successes == 0 && ended.ran.result == 0 {
        let says = told(call, std::slice::from_ref(&ended.ran.says));
        // The reload itself gives 0, and says that it begins.
        if !ended.ran.is_understood || line != "reload" {
            return Err(Stop::Refused(format!("The server says: {says}")));
        }
    }
    let is_failure = |text: &Text| text.as_str().contains("commands.reload.failure");
    let begun = Instant::now();
    let end = loop {
        // A quick one has ended before its line has.
        if ended.said.iter().any(is_failure) {
            break Some(());
        }
        if RELOADS.load(Relaxed) != before {
            break None;
        }
        if call.gate.is_over() {
            return Ok(End::Unclear("SoulMCP is stopping"));
        }
        if begun.elapsed() > PATIENCE {
            return Ok(End::Unclear("the server does not say how it has ended"));
        }
        let seconds = begun.elapsed().as_secs();
        call.is_at(None, &format!("The data packs are loaded, for {seconds} s"));
        let later = ended.later(Duration::from_millis(100));
        if later.as_ref().is_some_and(is_failure) {
            break Some(());
        }
    };
    // The lines come in batches.
    let waits = Instant::now();
    while waits.elapsed() < LINES {
        ended.later(LINES);
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(listens);
    let lines = std::mem::take(&mut *locked(&LINES_HEARD));
    Ok(match end {
        None => End::Counts(lines),
        Some(()) => End::Fails(told(call, &lines)),
    })
}

/// What of these ids the lines complain about.
pub fn complaints(call: &Call<'_>, lines: &[String], ids: &[String]) -> Option<String> {
    let is_named = |line: &&String| ids.iter().any(|id| names(line, id));
    let own: Vec<_> = lines.iter().filter(is_named).cloned().collect();
    (!own.is_empty()).then(|| told(call, &own))
}

/// Whether a line has this id in it, and not only a longer one.
fn names(line: &str, id: &str) -> bool {
    let is_letter = |c: char| c.is_ascii_alphanumeric() || "_-/".contains(c);
    line.match_indices(id).any(|(at, _)| {
        let before = line.get(..at).and_then(|text| text.chars().next_back());
        let after = line.get(at + id.len()..);
        let after = after.and_then(|text| text.chars().next());
        !before.is_some_and(is_letter) && !after.is_some_and(is_letter)
    })
}

/// The packs that are on, in their order.
pub fn on() -> Result<Vec<String>, Stop> {
    raw::strings(raw::data::data_packs).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_an_id_only_as_a_whole() {
        let line = "Failed to load function shop:open: Unknown command";
        assert!(names(line, "shop:open"));
        assert!(!names(line, "shop:op") && !names(line, "hop:open"));
        assert!(!names(
            "Failed to load function shop:open/now: x",
            "shop:open"
        ));
    }
}
