//! Questions that the program of an agent shows to whoever sits at it, beside the game and the
//! console. The first answer counts, wherever it comes from.
//!
//! A program of the newer protocol gets the question as the answer to its call and calls again with
//! what somebody has said. One of the older ones gets it through the stream of its call, which stays
//! open without a thread: [`Gate::settle`] looks after all of them once a second, and at once when
//! something has ended.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::json as data;

use super::{Gate, KEEP_ALIVE, Runner, other, work};
use crate::core::{Core, random};
use crate::hide::plain;
use crate::jobs::{Job, Phase, State};
use crate::journal::whole;
use crate::key::hex;
use crate::protocol::form::{Given, Reply};
use crate::protocol::{Ask, Era, Said, legacy, modern};
use crate::register::Function;
use crate::told::Told;
use crate::trust::Person;
use crate::usage::Full;
use crate::view::View;

/// Programs with the same key that are asked about the same job.
const MOST_AT_ONCE: usize = 4;
/// Letters of a question. What is longer cannot be shown whole, so it is only asked where there are
/// details.
const MOST_LETTERS: usize = 4000;

/// How a program is asked.
pub(super) enum Way {
    /// With this result: it calls again.
    Again(Map<String, Value>),
    /// Through the stream of its call, which is kept.
    Kept,
}

/// A program that shows a question.
#[derive(Debug)]
struct Shows {
    /// What only this program knows: the number of the job, and letters nobody can guess.
    token: String,
    job: u64,
    /// The key.
    id: String,
    /// The name of an older program, which has to be the same when it answers.
    session: Option<String>,
    /// What it calls itself.
    client: Option<String>,
    /// Whether somebody has answered there. Nothing else counts then.
    is_answered: bool,
    stream: Option<Arc<Mutex<Stream>>>,
}

/// The stream of a call that waits for its answer.
struct Stream {
    way: Box<dyn super::Way + Send>,
    /// The id of the call.
    request: Value,
    /// Whether the program knows that its question is settled.
    is_told: bool,
    /// Since when the job runs.
    runs: Option<Instant>,
    /// When it has said something last.
    spoke: Instant,
    is_over: bool,
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let request = &self.request;
        f.debug_tuple("Stream").field(request).finish()
    }
}

#[derive(Debug, Default)]
struct Table {
    shows: Vec<Shows>,
    /// The jobs that wait and were asked about in a program, and whether somebody has closed the
    /// question there: they are not asked again.
    asked: BTreeMap<u64, bool>,
}

/// All programs that show a question.
#[derive(Debug, Default)]
pub(super) struct Programs(Mutex<Table>);

impl Programs {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn forget(&self, token: &str) {
        self.table().shows.retain(|shows| shows.token != token);
    }
}

/// Letters nobody can guess.
pub(super) fn random_text() -> Option<String> {
    random::<16>().ok().map(|bytes| hex(&bytes))
}

/// What a program shows: what we know first, since some show only the beginning, then what others
/// have written, each marked as theirs, and all that the function is given. `None` if it is too long.
pub(super) fn text(job: &Job) -> Option<String> {
    let (asked, question) = (&job.asked, &job.asked.question);
    let mut lines = vec![plain(&question.text)];
    let words = |whose: &str, words: &String| format!("The {whose} writes: \"{}\"", plain(words));
    lines.extend(question.by_plugin.iter().map(|text| words("plugin", text)));
    lines.extend(question.words.iter().map(|text| words("agent", text)));
    let input = plain(&whole(&data::from_data(asked.input.clone()), "").to_string());
    if input != "{}" {
        lines.push(format!("With: {input}"));
    }
    lines.push(format!(
        "Agent {}, {}. A yes counts once, for exactly this. Question {} in the game.",
        asked.key, asked.function, job.number
    ));
    let text = lines.join("\n");
    (text.chars().count() <= MOST_LETTERS).then_some(text)
}

impl Gate {
    /// Asks the program of a call about the job that waits for a person. `None` if its key does not
    /// want that, or if it cannot be: then the agent hears that it waits, as always. `whose` is the
    /// key and the name of the program.
    pub(super) fn ask_program(
        &self,
        core: &Core,
        whose: (&str, Option<&str>),
        ask: &Ask,
        job: u64,
        way: &mut dyn super::Way,
    ) -> Option<Way> {
        let client = self.usage(whose.0).client();
        if ask.era == Era::Modern {
            let (token, text) = self.shows(core, (whose.0, None), client, job, None)?;
            return Some(Way::Again(modern::asks(&token, &text)));
        }
        whose.1?;
        // Known before it is asked, since it may answer at once.
        let (token, text) = self.shows(core, whose, client, job, None)?;
        let Some(mut way) = way.keep() else {
            self.programs.forget(&token);
            return None;
        };
        if way.send(&legacy::asks(&token, &text)).is_err() {
            self.programs.forget(&token);
            return Some(Way::Kept);
        }
        let stream = Stream {
            way,
            request: ask.id.clone(),
            is_told: false,
            runs: None,
            spoke: Instant::now(),
            is_over: false,
        };
        let mut table = self.programs.table();
        if let Some(shows) = table.shows.iter_mut().find(|shows| shows.token == token) {
            shows.stream = Some(Arc::new(Mutex::new(stream)));
        }
        drop(table);
        // Somebody may have answered in the meantime.
        self.settle(core);
        Some(Way::Kept)
    }

    /// Notes that a program shows a question, and answers its token and its text.
    fn shows(
        &self,
        core: &Core,
        (id, session): (&str, Option<&str>),
        client: Option<String>,
        number: u64,
        stream: Option<Arc<Mutex<Stream>>>,
    ) -> Option<(String, String)> {
        let key = core.key(id).filter(|key| key.asks_program)?;
        let job = self.jobs.get(number).filter(|job| job.asked.id == id)?;
        if !matches!(job.state, State::Waits(_)) {
            return None;
        }
        let text = text(&job)?;
        let token = format!("{number}.{}", random_text()?);
        let mut table = self.programs.table();
        match table.asked.get(&number) {
            Some(true) => return None,
            // The first time was counted with the question.
            Some(false) => {
                let limits = &core.settings.get().limits;
                let taken = self
                    .usage(id)
                    .question(key.limits(), limits, Instant::now());
                taken.ok()?;
            }
            None => drop(table.asked.insert(number, false)),
        }
        let same = |shows: &Shows| shows.job == number;
        if table.shows.iter().filter(|shows| same(shows)).count() >= MOST_AT_ONCE {
            let is_free = |shows: &Shows| same(shows) && shows.session.is_none();
            let oldest = table.shows.iter().position(is_free)?;
            table.shows.remove(oldest);
        }
        table.shows.push(Shows {
            token: token.clone(),
            job: number,
            id: id.to_owned(),
            session: session.map(str::to_owned),
            client,
            is_answered: false,
            stream,
        });
        Some((token, text))
    }

    /// Takes a message that is no request.
    pub(super) fn heard(
        &self,
        core: &Core,
        runner: &dyn Runner,
        view: &View,
        whose: (&str, Option<&str>),
        said: Said,
    ) -> Result<(), Full> {
        match said {
            Said::Reply(given) => {
                other(core, view, &self.usage(whose.0))?;
                let reply = given.reply.unwrap_or(Reply::Nothing);
                self.replied(core, runner, whose, &given.token, reply);
            }
            Said::Cancelled(request) => {
                other(core, view, &self.usage(whose.0))?;
                self.cancelled(whose, &request);
            }
            Said::Ask(_) | Said::Notice => {}
        }
        Ok(())
    }

    /// Takes what somebody at a program has answered. It counts only from the program that was asked,
    /// once, while the key still wants it and nobody else was faster. Then the job runs, and looks at
    /// the rights of the key again.
    fn replied(
        &self,
        core: &Core,
        runner: &dyn Runner,
        (id, session): (&str, Option<&str>),
        token: &str,
        reply: Reply,
    ) {
        let mut table = self.programs.table();
        let asked = table.shows.iter_mut().find(|shows| {
            let is_same = shows.id == id && shows.session.as_deref() == session;
            is_same && shows.token == token && !shows.is_answered
        });
        let Some(shows) = asked else {
            return;
        };
        shows.is_answered = true;
        let (number, client) = (shows.job, shows.client.clone());
        if reply == Reply::Nothing {
            table.asked.insert(number, true);
        }
        drop(table);
        let is_on = core.key(id).is_some_and(|key| key.asks_program);
        let counts = is_on && reply != Reply::Nothing;
        let job = counts.then(|| self.jobs.take(number, Instant::now()));
        let Some(job) = job.flatten() else {
            return self.settle(core);
        };
        let person = format!(
            "the program, {}",
            client.as_deref().unwrap_or("without a name")
        );
        let agrees = reply == Reply::Yes;
        runner.settled(&job, agrees);
        if !agrees {
            return self.declined(core, runner, &job, &person, "");
        }
        if let Err(error) = runner.beside(&job, Some(&person)) {
            let why = format!("A person has agreed, but it cannot begin. {error}");
            self.end_job(number, Told::error(why));
            self.settle(core);
        }
    }

    /// Answers a call that comes once more, with what somebody has said or without. It never begins
    /// anything by itself. The error says why the answer does not count.
    pub(super) fn called_again(
        &self,
        core: &Core,
        runner: &dyn Runner,
        id: &str,
        (function, input, player): (&Function, &Data, Option<&Person>),
        given: &Given,
        is_gone: &dyn Fn() -> bool,
    ) -> Result<Told, String> {
        let number = given.token.split('.').next();
        let number = number.and_then(|number| number.parse::<u64>().ok());
        let job = number.and_then(|number| self.jobs.get(number));
        let unknown = "This question is not open any more, and what came of it is not known here. \
            Look first, and call again only if it has not happened.";
        let job = job.filter(|job| job.asked.id == id).ok_or(unknown)?;
        // What was cut off by a restart has no input any more.
        let is_same = job.asked.input == *input || job.asked.input == Data::Null;
        let is_same = is_same && job.asked.player.as_ref() == player;
        if job.asked.function != function.name || !is_same {
            let why = "This answer belongs to another call, so it does not count, and nothing has \
                happened.";
            return Err(why.to_owned());
        }
        if let Some(reply) = given.reply {
            self.replied(core, runner, (id, None), &given.token, reply);
        }
        let wanted = || !self.is_over() && !is_gone();
        let job = self
            .jobs
            .wait(job.number, id, self.quick, false, &wanted)
            .ok_or(unknown)?;
        Ok(self.told(Some(function), &job))
    }

    /// What a program is told of a job it has asked about.
    fn told(&self, function: Option<&Function>, job: &Job) -> Told {
        match (&job.state, function) {
            (State::Ended(_, told), _) => {
                // A yes does not count if something has changed since; then there is a new question.
                let asks = told.is_error.then(|| self.jobs.question(&job.asked));
                Told {
                    asks: asks.flatten(),
                    ..told.clone()
                }
            }
            (_, Some(function)) => work::waits(function, job),
            (_, None) => Told::error("Your key may not do this any more."),
        }
    }

    /// Forgets the call with this id, which its program does not wait for any more. The question
    /// stays open for all others.
    fn cancelled(&self, (id, session): (&str, Option<&str>), request: &Value) {
        let mut table = self.programs.table();
        let own: Vec<_> = table
            .shows
            .iter()
            .filter(|shows| shows.id == id && shows.session.as_deref() == session)
            .filter_map(|shows| Some((shows.token.clone(), Arc::clone(shows.stream.as_ref()?))))
            .collect();
        for (token, stream) in own {
            // Whoever holds it is just answering.
            let Ok(mut stream) = stream.try_lock() else {
                continue;
            };
            if stream.request == *request {
                stream.is_over = true;
                table.shows.retain(|shows| shows.token != token);
            }
        }
    }

    /// Brings all programs that show a question up to date: whoever does not need to answer any more
    /// is told so, and what has ended is answered. Never waits for anybody.
    pub fn settle(&self, core: &Core) {
        let mut table = self.programs.table();
        if table.shows.is_empty() && table.asked.is_empty() {
            return;
        }
        let waits = |job: u64| self.jobs.phase(job) == Some(Phase::Waits);
        table.asked.retain(|job, _| waits(*job));
        // Whoever calls again hears by the number how it is.
        table
            .shows
            .retain(|shows| shows.session.is_some() || !shows.is_answered && waits(shows.job));
        let streams: Vec<_> = table
            .shows
            .iter()
            .filter_map(|shows| {
                let stream = Arc::clone(shows.stream.as_ref()?);
                let name = shows.session.clone();
                let token = shows.token.clone();
                Some((
                    stream,
                    token,
                    shows.job,
                    shows.is_answered,
                    shows.id.clone(),
                    name,
                ))
            })
            .collect();
        drop(table);
        for (stream, token, job, is_answered, id, name) in streams {
            // Whoever holds it does the same.
            let Ok(mut held) = stream.try_lock() else {
                continue;
            };
            if held.is_over || !self.goes_on(&mut held, &token, job, is_answered) {
                continue;
            }
            // The rest is said once: how it has ended, or that it goes on without this call.
            let view = core.view(&id);
            let told = self.jobs.get(job).map(|job| {
                let function = view
                    .as_ref()
                    .and_then(|view| view.function(&job.asked.function));
                self.told(function, &job)
            });
            let next = told.as_ref().and_then(|told| told.asks);
            let next = next.and_then(|next| {
                let client = self.usage(&id).client();
                let whose = (&*id, name.as_deref());
                self.shows(core, whose, client, next, Some(Arc::clone(&stream)))
            });
            self.programs.forget(&token);
            if let Some((token, text)) = next {
                (held.is_told, held.runs) = (false, None);
                // If it is gone, the next look finds that out.
                let _ = held.way.send(&legacy::asks(&token, &text));
                continue;
            }
            held.is_over = true;
            if let Some(told) = told {
                let answer = legacy::result(&held.request, told.result());
                let _ = held.way.send(&answer);
                held.way.end();
            }
        }
    }

    /// Looks after a stream while there is nothing to answer yet. Whether there is now.
    fn goes_on(&self, held: &mut Stream, token: &str, job: u64, is_answered: bool) -> bool {
        let phase = self.jobs.phase(job).filter(|_| !self.is_over());
        let Some(phase) = phase.filter(|_| !held.way.is_gone()) else {
            held.is_over = true;
            self.programs.forget(token);
            return false;
        };
        if !is_answered && !held.is_told && phase != Phase::Waits {
            held.is_told = true;
            let _ = held.way.send(&legacy::is_settled(token));
        }
        let now = Instant::now();
        let since = |time: Instant| -> Duration { now.saturating_duration_since(time) };
        match phase {
            Phase::Waits if !is_answered => {
                if since(held.spoke) >= KEEP_ALIVE {
                    held.spoke = now;
                    let _ = held.way.keep_alive();
                }
                false
            }
            Phase::Runs => since(*held.runs.get_or_insert(now)) >= self.quick,
            Phase::Waits | Phase::Ended => true,
        }
    }
}
