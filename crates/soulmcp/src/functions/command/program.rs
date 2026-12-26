//! One line of a command, run under the name of a key.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use soulkit_server::sdk::slots::Permission;
use soulkit_server::sdk::{
    Error, ErrorCode, NewProgram, OpenProgram, Owner, ProgramOutput, Text, World, scheduler,
    translations,
};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::tick::{Awake, failed};

/// How long the server may take to begin with a line.
const BEGINNING: Duration = Duration::from_secs(10);
/// How long it may take from then on. It ends each after 5 seconds by itself.
const WORKING: Duration = Duration::from_secs(15);
/// Bytes of messages that are kept of a line.
const MOST_BYTES: usize = 200_000;

/// How a line ended.
#[derive(Debug, Default)]
pub struct Ran {
    /// What it said, without colours, a message a line. Nothing is hidden in it yet.
    pub says: String,
    /// Whether the server has understood it. If not, nothing has happened.
    pub is_understood: bool,
    /// How often it has worked.
    pub successes: i64,
    /// The number it gives.
    pub result: i64,
    /// Whether there was more to say.
    pub is_cut: bool,
    /// Whether something of it still goes on.
    pub goes_on: bool,
}

/// What comes back from the server.
enum News {
    /// It has begun, or not.
    Begun(Result<(), Error>),
    Said(ProgramOutput),
}

fn refused(error: Error) -> Stop {
    match error.code() {
        ErrorCode::Limit => Stop::refused("Too many commands run at once. Try again."),
        _ => failed(error),
    }
}

/// A line that has ended, and what still comes of it.
pub struct Ended {
    /// How it ended.
    pub ran: Ran,
    /// What it said, as the server has sent it.
    pub said: Vec<Text>,
    news: Receiver<News>,
    _program: OpenProgram,
}

impl Ended {
    /// Waits so long at most for a message that comes after the end of the line.
    pub fn later(&self, time: Duration) -> Option<Text> {
        match self.news.recv_timeout(time) {
            Ok(News::Said(ProgramOutput::Message { text, .. })) => Some(text),
            _ => None,
        }
    }
}

/// Runs a line without its slash in a world, and waits until it has ended. `holds` answers which
/// permissions it has while it runs, from any thread.
pub fn run(
    call: &Call<'_>,
    world: World,
    line: &str,
    level: u8,
    holds: impl Fn(&str) -> Permission + Send + Sync + 'static,
) -> Result<Ran, Stop> {
    begin(call, world, line, level, holds).map(|ended| ended.ran)
}

/// The same for a line whose work goes on after its end.
pub fn begin(
    call: &Call<'_>,
    world: World,
    line: &str,
    level: u8,
    holds: impl Fn(&str) -> Permission + Send + Sync + 'static,
) -> Result<Ended, Stop> {
    // In an empty server that pauses no command would run.
    let _awake = Awake::hold()?;
    let (sender, news) = channel();
    let says = sender.clone();
    let program = NewProgram::new(call.view.key.name.as_str())
        .level(level)
        .permission(holds)
        .output(move |output| {
            // Nobody waits any more if this fails.
            let _ = says.send(News::Said(output));
        })
        .open()
        .map_err(refused)?;
    let (is_taken, own) = (Arc::new(AtomicBool::new(false)), line.to_owned());
    let (taken, as_whom) = (Arc::clone(&is_taken), program.sender());
    let task = scheduler::run_on(Owner::World(world.0), 0, move |ctx| {
        if !taken.swap(true, Ordering::AcqRel) {
            let ran = ctx.world(world.0).run_command(as_whom, &own);
            let _ = sender.send(News::Begun(ran.map(drop)));
        }
        Ok(())
    });
    let task = task.map_err(failed)?;
    let (mut ran, mut texts, mut bytes) = (Ran::default(), Vec::new(), 0);
    let mut end = Instant::now() + BEGINNING;
    loop {
        match news.recv_timeout(Duration::from_millis(100)) {
            Ok(News::Begun(Ok(()))) => end = Instant::now() + WORKING,
            Ok(News::Begun(Err(error))) => return Err(refused(error)),
            Ok(News::Said(ProgramOutput::Message { text, .. })) => {
                bytes += text.as_str().len();
                if bytes > MOST_BYTES {
                    ran.is_cut = true;
                } else {
                    texts.push(text);
                }
            }
            Ok(News::Said(ProgramOutput::Done {
                result,
                truncated,
                unfinished,
                not_run,
                ..
            })) => {
                if not_run {
                    return Err(Stop::refused(
                        "Nothing has happened: the server was too busy for the command. Try again.",
                    ));
                }
                ran.is_understood = result.parsed != 0;
                ran.successes = i64::from(result.successes);
                ran.result = i64::from(result.result);
                ran.is_cut |= truncated;
                ran.goes_on = unfinished;
                break;
            }
            Ok(News::Said(_)) | Err(RecvTimeoutError::Disconnected) => {
                return Err(Stop::Unclear(
                    "The server is stopping. Whether the command has run is not known.".to_owned(),
                ));
            }
            Err(RecvTimeoutError::Timeout) => {
                let is_late = !call.is_wanted() || Instant::now() > end;
                if !is_late {
                    continue;
                }
                if !is_taken.swap(true, Ordering::AcqRel) {
                    let _ = task.cancel();
                    call.go_on()?;
                    let why =
                        "Nothing has happened: the server has not come to it within 10 seconds.";
                    return Err(Stop::Failed(why.to_owned()));
                }
                if Instant::now() > end {
                    let why = "The command has begun, and the server has not said how it ended.";
                    return Err(Stop::Unclear(why.to_owned()));
                }
            }
        }
    }
    let said = texts.clone();
    let texts: Vec<_> = texts.into_iter().map(plain).collect();
    ran.says = texts.join("\n");
    Ok(Ended {
        ran,
        said,
        news,
        _program: program,
    })
}

/// A message in words.
fn plain(text: Text) -> String {
    translations::plain(text)
        .unwrap_or_else(|error| format!("(a message that cannot be read: {error})"))
}
