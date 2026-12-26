use std::sync::Arc;
use std::time::Instant;

use soulkit::arguments;
use soulkit::command::kind::Word;
use soulkit::command::{Call, Optional, Outcome, Sender};
use soulkit::message::{Click, Message, Tone};
use soulmcp_core::core::random_id;
use soulmcp_core::trust::Person;

use super::key::name;
use super::question::person;
use super::{KeyName, SOULMCP, refused};
use crate::{Command, SoulMcp};

/// The word that ends it.
const NO: &str = "no";

arguments! {
    struct Input for SoulMcp {
        key: Option<String> = Optional(KeyName),
        answer: Option<String> = Optional(Word),
    }
}

/// Who trusts whom: a player sees their own, whoever may list the keys all.
fn list(call: &Call<'_, SoulMcp>) -> Vec<Message> {
    let own = match call.sender() {
        Sender::Player(id) if !call.may("soulmcp.key.list") => Some(id),
        _ => None,
    };
    let mut all = call.own().gate.trusts.all();
    all.retain(|(_, who)| own.is_none_or(|own| own == who.id));
    if all.is_empty() {
        return vec![Message::new("trust.none")];
    }
    let mut lines = vec![Message::new("trust.title").arg(all.len()).heading()];
    lines.extend(all.iter().map(|(key, who)| {
        let line = Message::new("trust.line").arg(name(call.own(), key));
        let line = line.arg(who.name.as_str());
        let may_end = match call.sender() {
            Sender::Player(id) => id == who.id,
            _ => true,
        };
        if !may_end {
            return line;
        }
        let end = Message::new("trust.end").tone(Tone::Command);
        let end = end.click(Click::Suggest(format!("/soulmcp trust {} {NO}", call.own().key_name(key))));
        Message::dotted([line, end])
    }));
    lines
}

/// Ends it: a player for themself, the console for everybody.
fn end(call: &Call<'_, SoulMcp>, key: String) -> Outcome<SoulMcp> {
    let state = Arc::clone(call.own());
    let whose = match call.sender() {
        Sender::Player(id) => Some(id),
        _ => None,
    };
    let (gone, by) = (state.gate.trusts.end(&key, whose), person(call));
    if gone.is_empty() {
        return Message::new("trust.none-of").arg(name(&state, &key)).into();
    }
    Outcome::later(move |_| {
        for who in &gone {
            state.note_trust(&key, false, &who.name, &by);
        }
        let names: Vec<_> = gone.into_iter().map(|who| who.name).collect();
        let line = Message::new("trust.ended").arg(name(&state, &key));
        Ok(line.arg(names.join(", ")).into())
    })
}

pub const COMMAND: Command = Command::new(&["trust"], "soulmcp.trust", |given, call| {
    let input = Input::read(given)?;
    let Some(key) = input.key else {
        return Ok(list(call).into());
    };
    if input.answer.as_deref() == Some(NO) {
        return Ok(end(call, key));
    }
    let state = Arc::clone(call.own());
    // Nobody can say yes for somebody else, not even the console.
    let Sender::Player(id) = call.sender() else {
        return Err(Message::new("trust.only-player").into());
    };
    let agent = name(&state, &key);
    let written = state.key_name(&key);
    let Some(code) = input.answer else {
        // What only this chat shows. Else a sign, or an agent that runs commands in the name of
        // players, could say yes for them.
        let code = random_id().map_err(refused)?;
        let line = format!("/soulmcp trust {written} {code}");
        state.gate.trusts.offer(&key, id, code, Instant::now());
        let typed = Message::text(&line).tone(Tone::Command).click(Click::Suggest(line.clone()));
        let yes = Message::new("trust.yes").arg(typed);
        let asks = Message::new("trust.asks").arg(agent).arg(written);
        return Ok(vec![asks, yes].into());
    };
    let name = person(call);
    let who = Person { id, name: name.clone() };
    // Here on the tick, where they are still in the game.
    if !state.gate.trusts.accept(&key, who, &code, Instant::now()) {
        return Err(Message::new("trust.too-late").arg(written).into());
    }
    Ok(Outcome::later(move |_| {
        state.note_trust(&key, true, &name, &name);
        Ok(Message::new("trust.begun").arg(agent).arg(written).into())
    }))
})
.within(&SOULMCP)
.text("trust")
.takes(Input::PARAMS);
