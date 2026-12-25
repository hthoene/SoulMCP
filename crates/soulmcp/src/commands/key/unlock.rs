use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::{Call, Caller, Fault, Kind, Offers, Outcome, Required, Sender};
use soulkit::message::{Message, Tone};
use soulmcp_core::core::Change;
use soulmcp_core::lock::{About, LOCKS, Lock};

use super::super::{KeyName, SOULMCP, From, as_sender, refused};
use super::name;
use crate::state::State;
use crate::{Command, SoulMcp};

const ALL: &str = "all";

/// The name of a lock, or all of them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Locks;

impl Kind<SoulMcp> for Locks {
    type Value = Vec<&'static About>;

    fn parse(&self, text: &str, _: &dyn Caller<SoulMcp>) -> Result<Self::Value, Fault> {
        let is_meant = |about: &&About| text == ALL || about.name == text;
        let meant: Vec<_> = LOCKS.iter().filter(is_meant).collect();
        if meant.is_empty() {
            let known = Message::new("lock.unknown").arg(text).arg(names(LOCKS.iter()));
            return Err(Fault::all(text, known));
        }
        Ok(meant)
    }

    fn suggest(&self, _: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        for about in LOCKS {
            offers.add(about.name);
        }
        offers.add(ALL);
    }

    fn explain(&self) -> Message {
        Message::new("kind.lock")
    }
}

/// The names of locks, for people and the log.
pub(super) fn names<'a>(locks: impl Iterator<Item = &'a About>) -> String {
    let names: Vec<_> = locks.map(|about| about.name).collect();
    names.join(", ")
}

/// Says that a lock is lifted for the key with this name, and what that means.
pub(super) fn lifted(about: &About, key: Message) -> Message {
    let lock = Message::text(about.name).tone(Tone::Accent);
    let line = Message::new("key.lifted").arg(lock).arg(key);
    line.arg(Message::new(about.text))
}

/// Writes down that somebody has lifted locks of a key or put them back.
pub(super) fn note_locks<'a>(
    state: &State,
    caller: &dyn Caller<SoulMcp>,
    from: From,
    id: &str,
    (command, locks): (&str, impl IntoIterator<Item = &'a About>),
) {
    let person = match caller.sender() {
        Sender::Player(player) => caller.player_name(player),
        _ => None,
    };
    let person = person.unwrap_or_else(|| from.console());
    let names = names(locks.into_iter());
    let gate = &state.gate;
    gate.locks_changed(&state.core, state, id, (command, &names), &person);
}

/// Lifts locks of a key or puts them back, beside the tick, writes that down, and answers.
pub(super) fn turn(
    call: &Call<'_, SoulMcp>,
    id: String,
    locks: Vec<&'static About>,
    (command, change): (&'static str, fn(Vec<Lock>) -> Change),
    said: impl FnOnce(&[&'static About], &Message) -> Vec<Message> + Send + 'static,
) -> Outcome<SoulMcp> {
    let (state, from) = (Arc::clone(call.own()), From::now());
    Outcome::later(move |caller| {
        let change = change(locks.iter().map(|about| about.lock).collect());
        as_sender(caller, from, |by| state.core.change(&id, change, by)).map_err(refused)?;
        note_locks(&state, caller, from, &id, (command, locks.iter().copied()));
        state.connection.update(&state);
        Ok(said(&locks, &name(&state, &id)).into())
    })
}

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        lock: Vec<&'static About> = Required(Locks),
    }
}

pub const COMMAND: Command = Command::new(&["key unlock"], "soulmcp.key.unlock", |given, call| {
    let input = Input::read(given)?;
    let turned = ("key.unlock", Change::Lift as fn(_) -> _);
    Ok(turn(call, input.key, input.lock, turned, |locks, name| {
        locks.iter().map(|about| lifted(about, name.clone())).collect()
    }))
})
.within(&SOULMCP)
.text("key.unlock")
.takes(Input::PARAMS);
