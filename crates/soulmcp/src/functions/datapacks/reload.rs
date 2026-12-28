//! Checks data packs, loads them anew and hears how that ends.

use std::collections::BTreeSet;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use soulkit_server::sdk::event::ResourcesReloadFinish;
use soulkit_server::sdk::slots::Permission;
use soulkit_server::sdk::{
    Error, ErrorCode, Load, Mode, PackChange, PackProblem, Result as Done, World, abi,
    begin_check_packs, raw, reload_packs,
};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::command::program;
use super::super::tick::{Awake, failed};
use super::super::worlds::extra::MAIN;

/// How long the server may take. With many packs it needs some seconds, and more to check those
/// that make worlds.
const PATIENCE: Duration = Duration::from_secs(300);
/// How often a wait looks whether it should go on.
const LOOK: Duration = Duration::from_millis(100);
/// Problems that are told.
const MOST_PROBLEMS: usize = 10;
/// Letters of each.
const MOST_LETTERS: usize = 400;

/// How one reload has ended.
struct Ended {
    number: u64,
    is_by_command: bool,
    has_failed: bool,
    problems: Vec<PackProblem>,
}

/// Reloads that have ended since somebody waits, whoever began them.
static ENDED: Mutex<Option<Vec<Ended>>> = Mutex::new(None);
static NEWS: Condvar = Condvar::new();
/// Whoever changes packs does so alone.
static BUSY: Mutex<()> = Mutex::new(());

fn ended() -> MutexGuard<'static, Option<Vec<Ended>>> {
    ENDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hears of reloads from now on. In `load`.
pub fn listen<P: Send + 'static, M: Mode<P>>(load: &mut Load<P, M>) -> Done<()> {
    load.on::<ResourcesReloadFinish>().handle(|_, _, event| {
        if let Some(ended) = &mut *ended() {
            ended.push(Ended {
                number: event.number(),
                is_by_command: event.cause() == abi::events::reload_cause::COMMAND,
                has_failed: event.failed() != 0,
                problems: event.problems(),
            });
            NEWS.notify_all();
        }
        Ok(())
    })?;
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

/// Keeps what ends as long as it is there. It begins before the reload does, since that can end
/// before its number is known.
struct Hears;

impl Hears {
    fn begin() -> Self {
        *ended() = Some(Vec::new());
        Self
    }
}

impl Drop for Hears {
    fn drop(&mut self) {
        *ended() = None;
    }
}

/// Waits a moment for the end of the reload with this number, or else of one by a command.
fn end(number: Option<u64>) -> Option<Ended> {
    let is_it = |one: &Ended| number.map_or(one.is_by_command, |number| one.number == number);
    let take = |ended: &mut Option<Vec<Ended>>| {
        let ended = ended.as_mut()?;
        let place = ended.iter().position(is_it)?;
        Some(ended.swap_remove(place))
    };
    let mut all = ended();
    if let Some(end) = take(&mut all) {
        return Some(end);
    }
    let (mut all, _) = NEWS
        .wait_timeout(all, LOOK)
        .unwrap_or_else(PoisonError::into_inner);
    take(&mut all)
}

/// How a reload has ended.
#[derive(Debug)]
pub enum End {
    /// The packs count as they are now, except for what these tell.
    Counts(Vec<PackProblem>),
    /// The server could not read them, and goes on with what it had. The text says why.
    Fails(String),
    /// Nobody knows.
    Unclear(&'static str),
}

/// What begins a reload.
#[derive(Clone, Copy, Debug)]
pub enum How<'a> {
    /// The call of the server.
    Call(PackChange<'a>),
    /// A line of `/datapack`, for the place in the order, which the call does not take.
    Line(&'a str),
}

fn refused(error: Error) -> Stop {
    match error.code() {
        ErrorCode::Limit => Stop::refused(
            "Nothing has happened: the server is busy with other data packs. Try again.",
        ),
        ErrorCode::NotFound | ErrorCode::InvalidArgument | ErrorCode::Denied => {
            Stop::Refused(format!("Nothing has happened: the server says: {error}."))
        }
        _ => failed(error),
    }
}

/// Loads the packs anew, and waits until they are. Whether the caller may do that is settled by now.
/// It is not given up when nobody waits any more: what has begun has to be known.
pub fn run(call: &Call<'_>, how: How<'_>) -> Result<End, Stop> {
    // The end is told between two ticks.
    let _awake = Awake::hold()?;
    let _hears = Hears::begin();
    let number = match how {
        How::Call(change) => Some(reload_packs(change).map_err(refused)?),
        How::Line(line) => {
            by_command(call, line)?;
            None
        }
    };
    let begun = Instant::now();
    loop {
        if let Some(end) = end(number) {
            return Ok(if end.has_failed {
                let failed = end.problems.iter().filter(|one| one.fails_reload());
                End::Fails(told(call, failed))
            } else {
                End::Counts(end.problems)
            });
        }
        if call.gate.is_over() {
            return Ok(End::Unclear("SoulMCP is stopping"));
        }
        if begun.elapsed() > PATIENCE {
            return Ok(End::Unclear("the server does not say how it has ended"));
        }
        let seconds = begun.elapsed().as_secs();
        call.is_at(None, &format!("The data packs are loaded, for {seconds} s"));
    }
}

fn by_command(call: &Call<'_>, line: &str) -> Result<(), Stop> {
    let world = World::find(MAIN).map_err(failed)?;
    let holds = |node: &str| match node {
        "minecraft.command.datapack" => Permission::Allow,
        _ => Permission::Deny,
    };
    let ran = program::run(call, world, line, 2, holds)?;
    if ran.is_understood && ran.successes > 0 {
        return Ok(());
    }
    let says = hide::line(&call.view.hide().text(&ran.says), MOST_LETTERS);
    Err(Stop::Refused(format!("The server says: {says}")))
}

/// Has the server try a change of the packs without making it, and refuses one with which it could
/// not go on or not start again. `is_own` tells the files of which all has to count.
pub fn check(
    call: &Call<'_>,
    change: PackChange<'_>,
    is_own: impl Fn(&PackProblem) -> bool,
) -> Result<(), Stop> {
    let _awake = Awake::hold()?;
    let (sender, found) = channel();
    begin_check_packs(change, move |_, problems| {
        // Nobody waits any more if this fails.
        let _ = sender.send(problems);
        Ok(())
    })
    .map_err(refused)?;
    let begun = Instant::now();
    let problems = loop {
        match found.recv_timeout(LOOK) {
            Ok(problems) => break problems.map_err(failed)?,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::refused(
                    "Nothing has happened: the server is stopping.",
                ));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(why) = call.ended_by() {
            return Err(Stop::Failed(format!("{why} Nothing has happened.")));
        }
        let seconds = begun.elapsed().as_secs();
        if begun.elapsed() > PATIENCE {
            return Err(Stop::Failed(format!(
                "Nothing has happened: the server has not checked the data packs within {seconds} s."
            )));
        }
        call.is_at(
            None,
            &format!("The data packs are checked, for {seconds} s"),
        );
    };
    let is_bad = |one: &&PackProblem| {
        one.fails_reload() || one.fails_start() || one.is_left_out() && is_own(one)
    };
    let bad: Vec<_> = problems.iter().filter(is_bad).collect();
    if bad.is_empty() {
        return Ok(());
    }
    let what = if bad.iter().any(|one| one.fails_start()) {
        "the server would not start with the data packs any more"
    } else if bad.iter().any(|one| one.fails_reload()) {
        "the server could not read the data packs any more"
    } else {
        "the server would leave something of it out"
    };
    let mut why = told(call, bad.iter().copied());
    if bad.iter().any(|one| one.registry == DIMENSION) {
        why.push_str(
            " Of each dimension only the first mistake of what makes its land is named, so there can be \
             more: mend it and try again.",
        );
    }
    if bad.iter().any(|one| one.id.starts_with('#')) {
        why.push_str(
            " A tag cannot name what itself counts only from the next start on, unless as \
             {\"id\": \"\u{2026}\", \"required\": false}.",
        );
    }
    Err(Stop::Refused(format!(
        "Nothing has happened: {what}. {why}"
    )))
}

/// The registry of dimensions.
const DIMENSION: &str = "minecraft:dimension";

/// Problems in words, each with its pack and file as far as they are known. Texts of others can be
/// in them.
pub fn told<'a>(call: &Call<'_>, problems: impl Iterator<Item = &'a PackProblem>) -> String {
    // What a file breaks for all dimensions comes once for each, without the file.
    let mut known = BTreeSet::new();
    let is_new = |one: &&'a PackProblem| !one.file.is_empty() || known.insert(&one.message);
    let mut lines = each(call, problems.filter(is_new));
    let more = lines.len().saturating_sub(MOST_PROBLEMS);
    lines.truncate(MOST_PROBLEMS);
    if more > 0 {
        lines.push(format!("And {more} more."));
    }
    lines.join(" ")
}

/// The same, one by one.
pub fn each<'a>(call: &Call<'_>, problems: impl Iterator<Item = &'a PackProblem>) -> Vec<String> {
    let line = |one: &PackProblem| {
        let place = [&one.pack, &one.file, &one.id].map(String::as_str);
        let place = match place {
            ["", _, ""] => String::new(),
            ["", _, id] => format!("{} {id}: ", one.registry),
            [pack, file, _] => format!("{pack} {file}: "),
        };
        let text = call.view.hide().text(&format!("{place}{}", one.message));
        let text = hide::line(&text, MOST_LETTERS);
        if text.ends_with(['.', '\u{2026}']) {
            text
        } else {
            format!("{text}.")
        }
    };
    problems.map(line).collect()
}

/// The packs that are on, in their order.
pub fn on() -> Result<Vec<String>, Stop> {
    raw::strings(raw::data::data_packs).map_err(failed)
}
