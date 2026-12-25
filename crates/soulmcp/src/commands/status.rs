use soulkit::message::{Click, Message, Tone};
use soulmcp_core::gate::now;

use super::SOULMCP;
use crate::Command;
use crate::state::State;

const HOUR: u64 = 3600;

/// Whether agents can connect, and why not.
pub fn listening(state: &State) -> Message {
    if state.gate.is_over() {
        return Message::new("state.stopped");
    }
    if let Some(problem) = state.connection.problem() {
        return Message::new("state.problem").arg(problem);
    }
    match state.connection.url() {
        Some(url) => Message::new("state.listening").arg(url),
        None => Message::new("state.closed"),
    }
}

pub const COMMAND: Command = Command::new(&["status"], "soulmcp.status", |_, call| {
    let state = call.own();
    let (keys, now) = (state.core.keys(), now());
    let awake = keys.iter().filter(|(_, key)| !key.is_paused && !key.has_ended(now)).count();
    let functions = state.core.register().functions().len();
    let line = Message::new("state.keys").arg(keys.len()).arg(awake).arg(functions);
    let mut lines = vec![listening(state), line];
    if let Some(why) = state.connection.old_pair() {
        lines.push(Message::new("tls.old-in-use").arg(why));
    }
    for (id, key) in keys.iter() {
        let usage = state.gate.usage(id);
        if let Some(seen) = usage.seen().filter(|seen| seen.at + HOUR > now) {
            let line = Message::new("state.agent");
            let line = line.arg(Message::text(&key.name).tone(Tone::Accent));
            let client = usage.client().unwrap_or_else(|| "–".to_owned());
            let line = line.arg(client).arg(seen.from.to_string());
            lines.push(line.arg((now - seen.at) / 60));
        }
    }
    for job in state.gate.jobs.questions() {
        let details = Click::Run(format!("/soulmcp details {}", job.number));
        let line = Message::new("state.question").arg(job.number).arg(job.asked.key);
        lines.push(line.arg(job.asked.function).click(details));
    }
    Ok(lines.into())
})
.within(&SOULMCP)
.text("state");
