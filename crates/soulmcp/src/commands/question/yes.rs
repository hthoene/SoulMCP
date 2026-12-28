use std::time::{Duration, Instant};

use soulkit::arguments;
use soulkit::command::kind::Choice;
use soulkit::command::{Optional, Required};
use soulkit::message::Message;
use soulmcp_core::doors::asks_each_time;
use soulmcp_core::jobs::Job;
use soulmcp_core::told::Told;

use super::super::SOULMCP;
use super::{CONFIRM, Question, person, take};
use crate::connection::beside;
use crate::{Command, SoulMcp};

arguments! {
    struct Input for SoulMcp {
        number: Job = Required(Question),
        always: Option<()> = Optional(Choice(&[(&["always"], ())])),
    }
}

pub const COMMAND: Command = Command::new(&["yes"], CONFIRM, |given, call| {
    let Input { number: job, always } = Input::read(given)?;
    if always.is_some() && asks_each_time(&job.asked.function) {
        let line = Message::new("question.no-always").arg(job.asked.function.as_str());
        return Err(line.arg(job.number).into());
    }
    let (state, person) = (take(call, &job, true)?, person(call));
    let mut line = Message::new("question.agreed").arg(job.asked.key.as_str());
    if always.is_some() {
        let minutes = state.core.settings.get().confirm.always_minutes;
        let until = Instant::now() + Duration::from_secs(60 * u64::from(minutes));
        state.gate.usage(&job.asked.id).agree(&job.asked.function, until);
        line = Message::new("question.agreed-always").arg(job.asked.key.as_str());
        line = line.arg(job.asked.function.as_str()).arg(minutes);
    }
    // It may take long, and may need the tick this runs in.
    let number = job.number;
    let begun = beside(&state, move |state| {
        state.gate.work(&state.core, state.as_ref(), &job, Some(&person));
    });
    if let Err(error) = begun {
        let told = Told::error(format!("A person has agreed, but it cannot begin. {error}"));
        state.gate.end_job(number, told);
    }
    Ok(line.into())
})
.within(&SOULMCP)
.text("question.yes-command")
.takes(Input::PARAMS);
