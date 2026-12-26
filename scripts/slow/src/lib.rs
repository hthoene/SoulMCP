//! The slow plugin of the trials. It has one page with a setting, and what it is asked it does at
//! once. When it answers, the console says:
//!
//! - `/slow soon`: at once
//! - `/slow late <function> <milliseconds>`: so much later
//! - `/slow busy <function> <milliseconds>`: the same, and it does not return until then
//! - `/slow never <function>`: not at all
//!
//! `/talk` is for agents, too: it says who runs it and whether they have the permission `slow.talk`.
//! `/talk <text>` writes a warning.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use soulkit::config::{Current, Whole};
use soulkit_api::panel::{Owner as _, VERSION};
use soulkit_server::panel::{Pages, Panel, Settings as Page};
use soulkit_server::sdk::calls::{Answer, ApiOffer, Data};
use soulkit_server::sdk::{
    self, ArgType, Command, Concurrent, ConcurrentPlugin, Load, Owner, Result, Sender, Text, data,
    data_dir, warn,
};

soulkit::settings! {
    /// Settings of the slow plugin.
    struct Settings {
        /// A number that nobody needs.
        number: i64 = 1 => Whole(0, 1_000_000); mark(normal),
    }
}

/// What a function does with its answer.
#[derive(Clone, Copy)]
enum When {
    Late(Duration),
    Busy(Duration),
    Never,
}

#[derive(Default)]
struct Kept {
    when: BTreeMap<String, When>,
    /// Those that are never sent. Dropping them would tell the caller.
    owed: Vec<Answer>,
}

struct Slow;

fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

fn offer<'l>(
    offer: ApiOffer<'l, Slow, Concurrent>,
    function: &'static str,
    pages: &Pages,
    kept: &Arc<Mutex<Kept>>,
) -> ApiOffer<'l, Slow, Concurrent> {
    let (pages, kept) = (pages.clone(), Arc::clone(kept));
    offer.open_later(function, move |_, _, call, answer| {
        let when = lock(&kept).when.get(function).copied();
        let data = pages.answer(function, call.data());
        match when {
            None => answer.send(Ok(data)),
            Some(When::Late(time)) => {
                thread::spawn(move || {
                    thread::sleep(time);
                    // Nobody may wait any more.
                    let _ = answer.send(Ok(data));
                });
                Ok(())
            }
            Some(When::Busy(time)) => {
                thread::sleep(time);
                let _ = answer.send(Ok(data));
                Ok(())
            }
            Some(When::Never) => {
                lock(&kept).owed.push(answer);
                Ok(())
            }
        }
    })
}

fn command(kept: &Arc<Mutex<Kept>>) -> Command<Slow, Concurrent> {
    let own = Arc::clone(kept);
    let soon = Command::literal("soon").executes(move |_: &Slow, _, typed| {
        lock(&own).when.clear();
        typed.reply(&Text::plain("slow: soon"))?;
        Ok(1)
    });
    let own = Arc::clone(kept);
    let never = Command::argument("function", ArgType::Word).executes(move |_: &Slow, _, typed| {
        let function = typed.string("function").unwrap_or_default().to_owned();
        typed.reply(&Text::plain(format!("slow: {function} never")))?;
        lock(&own).when.insert(function, When::Never);
        Ok(1)
    });
    let timed = |word: &'static str, when: fn(Duration) -> When| {
        let own = Arc::clone(kept);
        let time = ArgType::Integer {
            min: Some(0),
            max: Some(600_000),
        };
        let time = Command::argument("milliseconds", time).executes(move |_: &Slow, _, typed| {
            let function = typed.string("function").unwrap_or_default().to_owned();
            let time = u64::try_from(typed.int("milliseconds").unwrap_or_default());
            typed.reply(&Text::plain(format!("slow: {function} {word}")))?;
            let time = Duration::from_millis(time.unwrap_or_default());
            lock(&own).when.insert(function, when(time));
            Ok(1)
        });
        let function = Command::argument("function", ArgType::Word).then(time);
        Command::literal(word).then(function)
    };
    Command::literal("slow")
        .requires_level(4)
        .then(soon)
        .then(Command::literal("never").then(never))
        .then(timed("late", When::Late))
        .then(timed("busy", When::Busy))
}

/// A command that programs may run, unlike the other one.
fn talk() -> Command<Slow, Concurrent> {
    let text = Command::argument("text", ArgType::GreedyString).executes(|_: &Slow, _, typed| {
        warn!("{}", typed.string("text").unwrap_or_default());
        Ok(1)
    });
    let who = Command::literal("talk").programs().then(text);
    who.executes(|_: &Slow, _, typed| {
        let said = match typed.sender() {
            Sender::Program(program) => {
                let may = program.has_permission("slow.talk")?;
                format!("the program {}, slow.talk: {may}", program.name()?)
            }
            Sender::Console => "the console".to_owned(),
            _ => "a player".to_owned(),
        };
        typed.reply(&Text::plain(said))?;
        Ok(7)
    })
}

impl ConcurrentPlugin for Slow {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let (settings, _) = Current::<Settings>::open(data_dir()?.join("config.toml"));
        let page = Page::new("settings", "Settings", &Arc::new(settings));
        let pages = Panel::new("slow").settings(page).pages();
        let kept = Arc::default();
        let all = load.offer("slow:panel", VERSION);
        let functions = ["describe", "page", "read", "check", "apply", "order"];
        functions
            .into_iter()
            .fold(all, |all, function| offer(all, function, &pages, &kept))
            .later_on(Owner::Background)
            .register()?;
        // For whoever calls it as a plugin does: it answers with what it got.
        let own = Arc::clone(&kept);
        let echo = move |data: &Data, answer: Answer| {
            if lock(&own).when.contains_key("echo") {
                lock(&own).owed.push(answer);
                return Ok(());
            }
            warn!("echo");
            answer.send(Ok(
                data!({ "got": data.clone(), "secret": "password=hunter2" }),
            ))
        };
        let guarded = echo.clone();
        load.offer("slow:plain", (1, 2))
            .open_later("echo", move |_, _, call, answer| echo(call.data(), answer))
            .restricted_later("guarded", move |_, _, call, answer| {
                guarded(call.data(), answer)
            })
            .later_on(Owner::Background)
            .register()?;
        load.command(command(&kept))?;
        load.command(talk())?;
        Ok(Self)
    }
}

sdk::export_plugin!(concurrent Slow);
