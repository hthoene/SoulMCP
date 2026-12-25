//! `/soulmcp yes`, `no` and `details`: questions of agents, answered by a person.

use std::sync::Arc;

use soulkit::command::{Call, Caller, Failure, Fault, Kind, Offers, Sender};
use soulkit::message::{Click, Message, Tone};
use soulmcp_core::hide::is_invisible;
use soulmcp_core::jobs::Job;
use soulmcp_core::node::FUNCTION;

use crate::state::State;
use crate::{Command, SoulMcp};

soulkit::area! { Command: details, no, yes }

/// The right to answer questions, and to hear of them.
pub const CONFIRM: &str = "soulmcp.confirm";
/// Letters of the input shown with a question. The details show all of it.
const MOST_LETTERS: usize = 200;

/// The number of a question that waits.
#[derive(Clone, Copy, Debug)]
struct Question;

impl Kind<SoulMcp> for Question {
    type Value = Job;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulMcp>) -> Result<Job, Fault> {
        let mut questions = caller.own().gate.jobs.questions().into_iter();
        let found = questions.find(|job| job.number.to_string() == text);
        found.ok_or_else(|| Fault::all(text, Message::new("question.unknown").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        for job in caller.own().gate.jobs.questions() {
            offers.add(&job.number.to_string());
        }
    }

    fn explain(&self) -> Message {
        Message::new("kind.question")
    }
}

/// What people see when an agent waits for them: first what we know, then what the agent has
/// written, as plain text on a line of its own that says so.
pub fn asked(job: &Job) -> Vec<Message> {
    let asked = &job.asked;
    let line = Message::new("question.asked");
    let line = line.arg(Message::text(&asked.key).tone(Tone::Accent));
    let question = &asked.question;
    let mut lines = vec![line.arg(plain(&question.text)).arg(asked.function.as_str())];
    if let Some(words) = &question.words {
        lines.push(Message::new("question.words").arg(plain(words)));
    }
    let input = plain(&asked.shown.to_string());
    if input != "{}" {
        let is_long = input.chars().count() > MOST_LETTERS;
        let start: String = input.chars().take(MOST_LETTERS).collect();
        let start = if is_long {
            format!("{start}…")
        } else {
            start
        };
        lines.push(Message::new("question.input").arg(start));
    }
    // What decides goes into the chat field first: nobody agrees with a slip of the mouse.
    let line = |command: &str| format!("/soulmcp {command} {}", job.number);
    let button = |text: Message, click| text.tone(Tone::Command).click(click);
    lines.push(Message::dotted([
        button(
            Message::new("question.yes").arg(job.number),
            Click::Suggest(line("yes")),
        ),
        button(Message::new("question.no"), Click::Suggest(line("no"))),
        button(
            Message::new("question.details"),
            Click::Run(line("details")),
        ),
    ]));
    lines
}

/// Without what could dress up a line: no control characters, no invisible ones.
pub fn plain(text: &str) -> String {
    let is_shown = |c: &char| !is_invisible(*c) && *c != '§';
    text.chars().filter(is_shown).collect()
}

/// Who answers, for the log and the agent.
pub fn person(call: &Call<'_, SoulMcp>) -> String {
    match call.sender() {
        Sender::Player(id) => {
            let name = call.caller().player_name(id);
            name.unwrap_or_else(|| soulkit::uuid::write(id))
        }
        _ => "console".to_owned(),
    }
}

/// Takes a question for whoever has typed the command. Nobody agrees to what they could not do
/// themself, and only one person answers.
fn take(call: &Call<'_, SoulMcp>, job: &Job, agrees: bool) -> Result<Arc<State>, Failure> {
    let state = call.own();
    let node = format!("{FUNCTION}{}", job.asked.function);
    if agrees && !call.may(&node) {
        return Err(Message::new("question.not-yours").arg(node).into());
    }
    let taken = state.gate.jobs.take(job.number, std::time::Instant::now());
    let gone = || Message::new("question.unknown").arg(job.number);
    taken.ok_or_else(gone)?;
    Ok(Arc::clone(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_cannot_dress_up_its_wish() {
        assert_eq!(plain("a\nb\u{202e}c§4d\u{200b}é"), "abc4dé");
    }
}
