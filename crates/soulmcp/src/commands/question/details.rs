use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};

use super::super::SOULMCP;
use super::{CONFIRM, Question, asked, plain};
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        number: soulmcp_core::jobs::Job = Required(Question),
    }
}

pub const COMMAND: Command = Command::new(&["details"], CONFIRM, |given, _| {
    let job = Input::read(given)?.number;
    let mut lines = asked(&job);
    let whole = serde_json::to_string_pretty(&job.asked.shown).unwrap_or_default();
    let whole = whole.lines().map(|line| Message::text(plain(line)).tone(Tone::Neutral));
    // Between the question and its buttons.
    let buttons = lines.pop();
    lines.truncate(1);
    lines.extend(whole.chain(buttons));
    Ok(lines.into())
})
.within(&SOULMCP)
.text("question.details-command")
.takes(Input::PARAMS);
