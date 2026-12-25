use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::kind::{PAGE, Whole};
use soulkit::command::page::page;
use soulkit::command::{Optional, Outcome, Setting};
use soulkit::message::{Click, Message, Tone};
use soulkit_server::sdk::calls::Data;
use soulkit_server::sdk::data;
use soulmcp_core::gate::now;
use soulmcp_core::hide::plain;

use super::SOULMCP;
use super::question::person;
use crate::connection::beside;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        number: Option<u32> = Optional(Whole(1, u32::MAX)),
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::new(&["undo"], "soulmcp.undo", |given, call| {
    let input = Input::read(given)?;
    let state = Arc::clone(call.own());
    let Some(number) = input.number else {
        return Ok(Outcome::later(move |_| {
            let undos = state.gate.undos.list(None);
            if undos.is_empty() {
                return Ok(Message::new("back.empty").into());
            }
            let now = now();
            let title = Message::new("back.title");
            let lines = page(title, &undos, input.page, "/soulmcp undo", |undo| {
                let line = Message::new("back.line").arg(undo.number);
                let line = line.arg(now.saturating_sub(undo.at) / 60);
                let line = line.arg(undo.key.as_str()).arg(plain(&undo.new.about));
                line.click(Click::Suggest(format!("/soulmcp undo {}", undo.number)))
            })?;
            Ok(lines.into())
        }));
    };
    let (sender, person) = (call.sender(), person(call));
    // It may take long, and may need the tick this runs in.
    // Without a thread the console says so.
    let _ = beside(&state, move |state| {
        let input: Data = data!({ "number": i64::from(number) });
        let gate = &state.gate;
        let told = gate.for_person(&state.core, state.as_ref(), "undo.run", input, &person);
        let undone = told.data.as_ref().and_then(|data| data["undone"].as_str());
        let line = match undone {
            Some(undone) => Message::new("back.done").arg(plain(undone)),
            None => Message::new("back.failed").arg(plain(&told.text)).tone(Tone::Error),
        };
        state.tell(sender, vec![line]);
    });
    Ok(Message::new("back.begins").into())
})
.within(&SOULMCP)
.text("back")
.takes(Input::PARAMS);
