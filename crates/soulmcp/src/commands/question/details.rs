use serde_json::Value;
use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::{Required, Setting};
use soulkit::message::{Message, Tone};
use soulkit_api::tools::json::from_data;
use soulmcp_core::hide::plain;
use soulmcp_core::journal::whole;

use super::super::SOULMCP;
use super::{CONFIRM, Question, asked};
use crate::{Command, SoulMcp};

/// Letters in a line of the chat.
const LINE: usize = 200;

arguments! {
    struct Input for SoulMcp {
        number: soulmcp_core::jobs::Job = Required(Question),
        page: Option<usize> = Setting('p', PAGE),
    }
}

/// Everything a function is given, field by field, a long one on several lines.
fn lines(input: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for (name, value) in input.as_object().into_iter().flatten() {
        let letters: Vec<_> = plain(&format!("{name}: {value}")).chars().collect();
        lines.extend(letters.chunks(LINE).map(String::from_iter));
    }
    lines
}

pub const COMMAND: Command = Command::new(&["details"], CONFIRM, |given, _| {
    let Input { number: job, page: number } = Input::read(given)?;
    let mut shown = asked(&job);
    let all = lines(&whole(&from_data(job.asked.input.clone()), ""));
    if !all.is_empty() {
        let buttons = shown.pop();
        // The beginning of what follows.
        shown.pop();
        let title = Message::new("question.details-title");
        let again = format!("/soulmcp details {}", job.number);
        let line = |line: &String| Message::text(line.clone()).tone(Tone::Value);
        shown.extend(page(title, &all, number, &again, line)?);
        shown.extend(buttons);
    }
    Ok(shown.into())
})
.within(&SOULMCP)
.text("question.details-command")
.takes(Input::PARAMS);
