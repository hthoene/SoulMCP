//! Events on their way to agents: who hears of what, and how long somebody waits.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Call, Far, Gate, Runner, now};
use crate::core::Core;
use crate::events::{Event, JOBS, Wanted};
use crate::hide::{Hide, clean};
use crate::jobs::{Job, State};
use crate::time;
use crate::told::{Stop, Told};
use crate::view::View;

/// Letters of a text in an event.
const MOST_TEXT: usize = 500;
/// How long somebody sleeps before they look whether their key may still hear of it.
const LOOK: Duration = Duration::from_secs(1);

/// An event as an agent gets it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToldEvent {
    /// Its number.
    pub number: u64,
    /// Its kind.
    pub kind: String,
    /// When it was, or only the day.
    pub time: String,
    /// Its fields, without what is hidden.
    pub fields: Value,
    /// Whether they hold text of strangers.
    pub foreign: bool,
}

/// What an agent has waited for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// The events, the oldest first.
    pub events: Vec<ToldEvent>,
    /// What to give as `after` for those behind them.
    pub last: u64,
    /// Whether some are gone.
    pub missed: bool,
    /// Whether there are more already.
    pub is_more: bool,
}

/// The fields of an event without what the key may not read, and short.
fn shown(value: Value, hide: &mut Hide) -> Value {
    match value {
        Value::String(text) => {
            let text = if text.starts_with('/') {
                hide.command(&text)
            } else {
                hide.text(&text)
            };
            Value::String(match text.char_indices().nth(MOST_TEXT) {
                Some((end, _)) => format!("{}…", text.get(..end).unwrap_or_default()),
                None => text,
            })
        }
        Value::Array(all) => all.into_iter().map(|value| shown(value, hide)).collect(),
        Value::Object(fields) => {
            let fields = fields.into_iter();
            let fields = fields.map(|(name, value)| (clean(&name), shown(value, hide)));
            fields.collect()
        }
        other => other,
    }
}

/// Events as this key sees them.
pub(super) fn told_events<'a>(
    core: &Core,
    view: &'a View,
    events: impl Iterator<Item = (u64, Event)> + 'a,
) -> impl Iterator<Item = ToldEvent> + 'a {
    let private = &core.settings.get().private;
    let hide = view.hide();
    let mut hide = hide.with_commands(&private.shown_commands, &private.login_commands);
    let sees_private = view.rights.sees_private();
    events.map(move |(number, event)| ToldEvent {
        number,
        time: if event.hides_time && !sees_private {
            time::day(event.at)
        } else {
            time::text(event.at)
        },
        fields: shown(event.fields, &mut hide),
        foreign: view.kind(&event.kind).is_some_and(|kind| kind.what.foreign),
        kind: event.kind,
    })
}

impl Gate {
    /// Keeps these kinds from now on, and lets the runner look for them if that is new.
    /// Gives the number behind which nothing of them is lost.
    pub(super) fn follow(&self, runner: &dyn Runner, kinds: &[String]) -> u64 {
        let (is_new, last) = self.events.follow(kinds, Instant::now());
        if is_new {
            runner.follows();
        }
        last
    }

    /// Lets the kinds rest that nobody follows any more.
    pub fn tidy_events(&self, core: &Core, runner: &dyn Runner) {
        if self.events.followed().is_empty() {
            return;
        }
        let views = if self.is_over() {
            Vec::new()
        } else {
            core.active_views(now())
        };
        let hears = |kind: &str| views.iter().any(|view| view.kind(kind).is_some());
        let sees_private = views.iter().any(|view| view.rights.sees_private());
        if self.events.tidy(Instant::now(), hears, sees_private) {
            runner.follows();
        }
    }

    /// Notes how a job that runs has ended, and tells its key.
    pub fn end_job(&self, number: u64, told: Told) {
        self.jobs.end(number, told, Instant::now());
        self.job_changed(number);
    }

    /// Tells a key how far a job of it is, if it follows that.
    pub(super) fn job_changed(&self, number: u64) {
        if !self.events.is_followed(JOBS) {
            return;
        }
        if let Some(job) = self.jobs.get(number) {
            self.tell_job(&job);
        }
    }

    pub(super) fn tell_job(&self, job: &Job) {
        let far = Far::of(job);
        let mut fields = json!({ "job": far.job, "what": far.what, "state": far.state });
        let why = match &job.state {
            State::Ended(_, told) if told.is_error => far.why,
            _ => None,
        };
        if let Some(why) = why {
            fields["why"] = why.into();
        }
        self.events.tell(Event {
            kind: JOBS.to_owned(),
            at: now(),
            fields,
            whose: Some(job.asked.id.clone()),
            ..Event::default()
        });
    }
}

impl Call<'_> {
    /// Waits until something of these kinds happens behind the number `after`, or behind now, but not
    /// longer than `time`. The rights of the key are looked at anew each second and before anything
    /// is told.
    pub fn wait_events(
        &self,
        kinds: &[String],
        mut after: Option<u64>,
        limit: usize,
        time: Duration,
    ) -> Result<Heard, Stop> {
        let end = Instant::now() + time;
        let events = &self.gate.events;
        let bytes = self.settings().answers.size_kb * 700;
        let gone = || Stop::refused("Your key may not hear of this any more.");
        loop {
            self.go_on()?;
            let view = self.core.view(self.id).ok_or_else(gone)?;
            let kinds: Vec<_> = kinds
                .iter()
                .filter(|kind| view.kind(kind).is_some())
                .cloned()
                .collect();
            if kinds.is_empty() {
                return Err(gone());
            }
            // From this moment on, or what happens before the look below would never be told.
            let followed = self.gate.follow(self.runner, &kinds);
            let start = *after.get_or_insert(followed);
            let news = events.news(&Wanted {
                id: self.id,
                sees_private: view.rights.sees_private(),
                kinds: &kinds,
                after: Some(start),
                limit,
                bytes,
            });
            let left = end.saturating_duration_since(Instant::now());
            if news.events.is_empty() && !news.missed && !left.is_zero() {
                after = Some(news.last);
                events.wait(news.last, left.min(LOOK));
                continue;
            }
            // Much can have changed since the first look.
            let is_same = self
                .core
                .view(self.id)
                .is_some_and(|now| Arc::ptr_eq(&now, &view));
            if !is_same {
                continue;
            }
            self.go_on()?;
            let told = told_events(self.core, &view, news.events.into_iter());
            let told: Vec<_> = told.collect();
            if told.iter().any(|event| event.foreign) {
                self.reads_foreign();
            }
            return Ok(Heard {
                events: told,
                last: news.last,
                missed: news.missed,
                is_more: news.is_more,
            });
        }
    }
}
