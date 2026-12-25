use soulkit::arguments;
use soulkit::command::kind::Words;
use soulkit::command::{Optional, Outcome, Required};
use soulkit::message::Message;
use soulmcp_core::jobs::Job;

use super::super::SOULMCP;
use super::{CONFIRM, Question, person, take};
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        number: Job = Required(Question),
        reason: Option<String> = Optional(Words),
    }
}

pub const COMMAND: Command = Command::new(&["no"], CONFIRM, |given, call| {
    let Input { number: job, reason } = Input::read(given)?;
    let (state, person) = (take(call, &job, false)?, person(call));
    Ok(Outcome::later(move |_| {
        let why = reason.as_deref().unwrap_or_default();
        state.gate.declined(&state.core, state.as_ref(), &job, &person, why);
        Ok(Message::new("question.declined").arg(job.asked.key).into())
    }))
})
.within(&SOULMCP)
.text("question.no-command")
.takes(Input::PARAMS);
