use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::message::{Click, Message, Tone};

use super::super::SOULMCP;
use crate::state::now;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::new(&["key list"], "soulmcp.key.list", |given, call| {
    let input = Input::read(given)?;
    let keys = call.own().core.keys();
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
