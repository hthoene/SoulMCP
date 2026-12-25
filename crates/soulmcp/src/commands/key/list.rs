use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::message::{Click, Message, Tone};

use super::super::SOULMCP;
use soulmcp_core::gate::now;
use soulmcp_core::time;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::new(&["key list"], "soulmcp.key.list", |given, call| {
    let input = Input::read(given)?;
    let own = call.own();
    let keys = own.core.keys();
    if keys.is_empty() {
        return Ok(Message::new("key.none").into());
    }
    let (all, now): (Vec<_>, _) = (keys.iter().collect(), now());
    let title = Message::new("key.title").arg(all.len());
    let lines = page(title, &all, input.page, "/soulmcp key list", |(id, key)| {
        let rights = Click::Run(format!("/soulmcp key rights {id}"));
        let name = Message::text(&key.name).tone(Tone::Accent).click(rights);
        let line = if key.has_ended(now) {
            Message::new("key.line-ended")
        } else if key.is_paused {
            Message::new("key.line-paused")
        } else if let Some(seen) = own.gate.usage(id).seen() {
            let (at, from) = (time::text(seen.at), seen.from.to_string());
            let line = Message::new("key.line-seen").arg(name);
            let line = line.arg(key.level.as_str()).arg(at).arg(from);
            return line.tone(Tone::Neutral);
        } else {
            Message::new("key.line")
        };
        line.arg(name).arg(key.level.as_str()).tone(Tone::Neutral)
    })?;
    Ok(lines.into())
})
.within(&SOULMCP)
.text("key.list")
.takes(Input::PARAMS);
