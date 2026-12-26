//! Calls that end later: work on a thread of its own, questions people have answered, and what was
//! cut off when the server stopped. An agent knows each by its number.

use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use soulkit_api::sdk::calls::Data;
use soulkit_api::tools::Class;

use super::{Call, Gate, Run, Runner, Visitor, behalf, counts, in_words, line, now, safely};
use crate::core::Core;
use crate::doors;
use crate::jobs::{Asked, Job, State};
use crate::journal::{Line, Shown, What};
use crate::key::Hash;
use crate::node::FUNCTION;
use crate::register::Function;
use crate::time;
use crate::told::{Picture, Question, Stop, Told};
use crate::view::View;

/// How long an agent waits for long work before it gets the number of the job instead.
pub(super) const QUICK: Duration = Duration::from_secs(5);
/// What was cut off longer ago than this is told to nobody any more, in seconds.
const TOLD: u64 = 24 * 3600;

impl Call<'_> {
    /// Asked before each step of what takes longer. An error if it shall not go on: it was cancelled,
    /// nobody waits for it any more, SoulMCP stops, or the key may not do this any more.
    pub fn go_on(&self) -> Result<(), Stop> {
        let Some(why) = self.ended_by() else {
            return Ok(());
        };
        let stays = match self.function.tool.class {
            Class::Read => "",
            _ => " What had happened by then stays.",
        };
        Err(Stop::Failed(format!("{why}{stays}")))
    }

    /// Why it shall not go on, if so.
    pub fn ended_by(&self) -> Option<&'static str> {
        Some(if self.gate.is_over() {
            "SoulMCP has stopped it."
        } else if let Some(number) = self.job {
            if self.gate.jobs.is_cancelled(number) {
                "It was cancelled."
            } else if !self.is_trusted() {
                "The player you build for has left the game or does not trust you any more."
            } else if !self.may_still() {
                "Your key may not do this any more."
            } else {
                return None;
            }
        } else if (self.is_gone)() {
            "Nobody waits for it any more."
        } else {
            return None;
        })
    }

    /// Whether [`go_on`](Self::go_on) has nothing against it.
    pub fn is_wanted(&self) -> bool {
        self.go_on().is_ok()
    }

    /// Whether the key may do now what it could when the call began.
    fn may_still(&self) -> bool {
        let Some(view) = self.core.view(self.id) else {
            return false;
        };
        let has_it = view.function(&self.function.name).is_some();
        // Another area counts for what begins from now on.
        let same_places =
            view.key.worlds == self.view.key.worlds && view.key.area == self.view.key.area;
        has_it && same_places && counts(&view.key).is_ok() && view.lacks(self.function).is_none()
    }

    /// Says how far it is, for the agent: the share that is done, if that is known, and what it is
    /// doing, in a few words.
    pub fn is_at(&self, share: Option<f64>, doing: &str) {
        if let Some(number) = self.job {
            self.gate.jobs.is_at(number, share, doing);
        }
    }

    /// Waits until a job of this key has ended, at most so long, and answers how far it is, with
    /// what there is to see.
    pub fn wait_job(&self, number: u64, time: Duration) -> Option<(Far, Option<Picture>)> {
        let wanted = || self.is_wanted();
        let job = self.gate.jobs.wait(number, self.id, time, true, &wanted)?;
        let view = self.core.view(self.id)?;
        let job = seen(job, &view);
        let far = Far::of(&job);
        let picture = match job.state {
            State::Ended(_, told) => told.picture,
            _ => None,
        };
        Some((far, picture))
    }

    /// Takes back a question to a person, or tells work to stop at its next step. `None` if the key
    /// has no such job.
    pub fn cancel_job(&self, number: u64) -> Option<()> {
        let (job, was_question) = self.gate.jobs.cancel(number, self.id, Instant::now())?;
        if was_question {
            let why = "the agent has taken it back";
            self.gate.write_job(self.core, self.runner, &job, None, why);
        }
        Some(())
    }

    /// All jobs of the key, the newest first.
    pub fn jobs(&self) -> Vec<Far> {
        let Some(view) = self.core.view(self.id) else {
            return Vec::new();
        };
        let all = self.gate.jobs.of(self.id).into_iter();
        all.map(|job| Far::of(&seen(job, &view))).collect()
    }
}

impl Gate {
    /// Begins work that takes long, on a thread of its own. Whoever is quick answers at once, all
    /// others are a job. The error says why nothing has begun.
    pub(super) fn start(
        &self,
        core: &Core,
        runner: &dyn Runner,
        function: &Function,
        run: Run<'_>,
    ) -> Result<Told, String> {
        let question = {
            let undo = std::cell::Cell::new(None);
            let call = self.handed(core, runner, function, &run, false, &undo);
            let is_confirmed = call.is_confirmed;
            match safely(|| runner.check(call)) {
                Ok(question) => question,
                Err(Stop::Ask(question)) if is_confirmed => Some(question),
                Err(Stop::Ask(question)) => {
                    return Ok(self.ask(core, runner, function, &run, question));
                }
                Err(Stop::Refused(why) | Stop::Failed(why) | Stop::Unclear(why)) => {
                    return Err(why);
                }
            }
        };
        let title = function.title();
        let question = question.unwrap_or_else(|| match in_words(run.shown.value()) {
            input if input.is_empty() => title.as_str().into(),
            input => format!("{title}: {input}").into(),
        });
        let settings = core.settings.get();
        let most = run.view.key.limits().jobs_at_once;
        let most = most.unwrap_or(settings.limits.jobs_at_once);
        let id = &run.visitor.id;
        let asked = Asked {
            id: id.clone(),
            key: run.view.key.name.clone(),
            function: function.name.clone(),
            player: run.player.cloned(),
            input: run.input,
            shown: run.shown.clone(),
            question: behalf::about(question, run.player),
        };
        let (job, is_new) = self
            .jobs
            .start(asked, most)
            .map_err(crate::usage::Full::why)?;
        if is_new {
            self.journal.numbered(job.number);
        }
        if is_new && let Err(error) = runner.beside(&job, None) {
            self.jobs.forget(job.number);
            return Err(format!("Nothing has happened: it cannot begin. {error}"));
        }
        let wanted = || !self.is_over() && !(run.is_gone)();
        let far = self.jobs.wait(job.number, id, self.quick, false, &wanted);
        let Some(job) = far else {
            return Err("It has ended, and another call of yours has got the answer.".to_owned());
        };
        if let State::Ended(_, told) = job.state {
            if !(run.is_gone)() {
                self.jobs.forget(job.number);
                self.events.forget_job(job.number);
            }
            return Ok(told);
        }
        if function.tool.class == Class::Read && is_new {
            // The others stand there already. Without this nobody would know of it after a crash.
            let about = job.asked.question.to_string();
            let line = Line {
                input: Some(run.shown),
                job: Some(job.number),
                about: Some(&about),
                player: run.player.map(|player| player.name.as_str()),
                ..line(What::Begins, run.view, run.visitor, &function.name)
            };
            let _ = self.write(core, runner, &line);
        }
        Ok(waits(function, &job))
    }

    /// Does the work of a job, exactly as it was asked, if the key still may: long work, or what a
    /// `person` has agreed to, in a job that comes from [`Jobs::take`](crate::jobs::Jobs::take).
    /// This takes as long as the function.
    pub fn work(&self, core: &Core, runner: &dyn Runner, job: &Job, person: Option<&str>) {
        let view = core
            .view(&job.asked.id)
            .filter(|view| counts(&view.key).is_ok());
        let function = view.as_ref().and_then(|view| {
            let function = view.function(&job.asked.function)?;
            view.lacks(function).is_none().then_some(function)
        });
        if person.is_some() {
            self.job_changed(job.number);
        }
        let player = job.asked.player.as_ref();
        let is_trusted = player.is_none_or(|who| self.trusts.holds(&job.asked.id, who.id));
        let told = if let (Some(view), Some(function), true) = (&view, function, is_trusted) {
            let usage = self.usage(&job.asked.id);
            let from = usage
                .seen()
                .map_or(IpAddr::from([0, 0, 0, 0]), |seen| seen.from);
            let visitor = Visitor {
                id: job.asked.id.clone(),
                from,
                hash: Hash::default(),
            };
            let run = Run {
                view,
                visitor: &visitor,
                usage: &usage,
                input: job.asked.input.clone(),
                player: job.asked.player.as_ref(),
                shown: &job.asked.shown,
                is_preview: false,
                job: Some(job),
                person,
                is_gone: &|| false,
            };
            self.run(core, runner, function, &run)
        } else {
            let why = if is_trusted {
                "your key may not do this any more, so nothing has happened"
            } else {
                "the player it was for has left the game or does not trust you any more, so \
                 nothing has happened"
            };
            self.write_job(core, runner, job, person, why);
            Told::error(match person {
                Some(_) => format!("A person has agreed, but {why}."),
                None => format!("Meanwhile {why}."),
            })
        };
        // Nothing if its function wants a person to agree first: then it waits.
        self.end_job(job.number, told);
        self.settle(core);
    }

    /// Goes on after a restart, once, before the first agent comes: tells the keys what was cut off,
    /// and gives no number twice. Touches files.
    pub fn catch_up(&self, core: &Core, runner: &dyn Runner) {
        if self.is_caught_up.swap(true, Ordering::AcqRel) {
            return;
        }
        let (last, open) = self.journal.jobs();
        let mut cut_off = Vec::new();
        for line in open {
            let text = |name: &str| line[name].as_str().unwrap_or_default().to_owned();
            let Some(number) = line["job"].as_u64() else {
                continue;
            };
            let has_begun = line["what"] != "asks";
            let why = if has_begun {
                "The server stopped while it ran. It may have happened in part: look first, and do \
                 not simply call again."
            } else {
                "The server was started anew before a person had answered, so nothing has happened."
            };
            let (id, function, about) = (text("id"), text("function"), text("about"));
            let key = text("key");
            // From now on it has ended, for the next start.
            let ended = Line {
                job: Some(number),
                why: Some(why),
                ..Line::new(What::Failed, (&key, &id), &function)
            };
            let _ = self.write(core, runner, &ended);
            let at = time::parse(&text("time")).unwrap_or_default();
            if at + TOLD > now() && core.key(&id).is_some() {
                let asked = Asked {
                    question: Question::from(if about.is_empty() {
                        function.clone()
                    } else {
                        about
                    }),
                    id,
                    key,
                    function,
                    player: None,
                    input: Data::Null,
                    shown: Shown::of(&line["input"]),
                };
                cut_off.push((number, at, asked, Told::error(why)));
            }
        }
        self.jobs.go_on_from(last, cut_off, Instant::now());
    }
}

/// A job as its key may see it now: what a function has answered goes with the right to it. That it
/// has run stays, so that nobody calls it again.
pub(super) fn seen(mut job: Job, view: &View) -> Job {
    let name = &job.asked.function;
    let may = match view.function(name) {
        Some(function) => view.lacks(function).is_none(),
        // Its plugin may only be gone for now.
        None => view.rights.allow(&format!("{FUNCTION}{name}")),
    };
    if let State::Ended(_, told) = &mut job.state
        && !told.is_error
        && !may
    {
        *told = Told::error(
            "It has run, but your key may not do this any more, so its answer is not passed on.",
        );
    }
    job
}

/// The answer to a call that has not ended yet.
pub(super) fn waits(function: &Function, job: &Job) -> Told {
    Told {
        is_error: doors::promises_output(&function.tool),
        job: Some(job.number),
        asks: matches!(job.state, State::Waits(_)).then_some(job.number),
        ..Told::fields(Far::of(job).fields())
    }
}

/// How far a job is, as its agent sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Far {
    /// Its number.
    pub job: u64,
    /// The function that was called.
    pub function: String,
    /// What it does, or what would happen after a yes.
    pub what: String,
    /// In a few words.
    pub state: &'static str,
    /// When it was called, in seconds since 1970.
    pub at: u64,
    /// The share that is done, from 0 to 1.
    pub share: Option<f64>,
    /// What it is doing at the moment.
    pub doing: Option<String>,
    /// What the function has answered.
    pub answer: Option<Value>,
    /// Why it has not done what was asked.
    pub why: Option<String>,
    /// Seconds a person still has to answer.
    pub seconds_left: Option<u64>,
    /// What to do now.
    pub hint: Option<String>,
}

impl Far {
    pub(super) fn of(job: &Job) -> Self {
        let state = match &job.state {
            State::Waits(_) => "waiting for a person",
            State::Runs => "running",
            State::Ended(_, told) if told.is_error => "not done",
            State::Ended(..) => "done",
        };
        let (answer, why) = match &job.state {
            State::Ended(_, told) if told.data.is_some() => (told.data.clone(), None),
            State::Ended(_, told) => (None, Some(told.text.clone())),
            _ => (None, None),
        };
        let why = why.filter(|why| !why.is_empty());
        let seconds_left = match job.state {
            State::Waits(until) => Some(until.saturating_duration_since(Instant::now()).as_secs()),
            _ => None,
        };
        let number = job.number;
        let hint = match job.state {
            State::Waits(_) => Some(format!(
                "Nothing has happened yet, and without an answer in time nothing will. A person \
                 agrees with /soulmcp yes {number} or refuses with /soulmcp no {number}: tell your \
                 user. Wait with jobs_wait or do something else first, but do not call again."
            )),
            State::Runs if job.is_cancelled => Some(
                "It was told to stop and does so after the step it is in, if it can. jobs_wait says \
                 what came of it."
                    .to_owned(),
            ),
            State::Runs => Some(
                "It goes on by itself. jobs_wait says when it has ended and what came of it, and \
                 jobs_cancel stops it. Do not call again."
                    .to_owned(),
            ),
            State::Ended(..) => None,
        };
        let runs = matches!(job.state, State::Runs);
        Self {
            job: number,
            function: job.asked.function.clone(),
            what: job.asked.question.to_string(),
            state,
            at: job.at,
            share: job.share.filter(|_| runs),
            doing: job.doing.clone().filter(|_| runs),
            answer,
            why,
            seconds_left,
            hint,
        }
    }

    pub(super) fn fields(self) -> Value {
        let mut fields = json!({ "job": self.job, "what": self.what, "state": self.state });
        let more = [
            ("done", self.share.map(Value::from)),
            ("doing", self.doing.map(Value::from)),
            ("answer", self.answer),
            ("why", self.why.map(Value::from)),
            ("seconds-left", self.seconds_left.map(Value::from)),
            ("hint", self.hint.map(Value::from)),
        ];
        for (name, value) in more {
            if let Some(value) = value {
                fields[name] = value;
            }
        }
        fields
    }
}
