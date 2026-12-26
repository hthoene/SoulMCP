//! Jobs in the form of MCP, as tasks: a program that knows them follows its long call by itself, and
//! its agent need not wait for it. They are the same jobs as those of `jobs.list`.

use std::time::Instant;

use serde_json::{Map, Value, json};

use super::beside::Whose;
use super::work::{Far, seen};
use super::{Gate, Visitor, fields, now};
use crate::jobs::{Job, KEPT, State};
use crate::key::{Hash, hash, hex};
use crate::protocol::{Ask, Wrong, code};
use crate::time;
use crate::view::View;

/// How soon a program asks again how far a task is, in milliseconds, and how soon later on.
const AGAIN_MS: [u32; 2] = [2_000, 10_000];
/// Seconds after which a task takes long.
const LONG: u64 = 20;

/// Whether the key follows and ends its jobs.
pub(super) fn has_them(view: &View) -> bool {
    ["jobs.wait", "jobs.cancel"]
        .iter()
        .all(|name| view.function(name).is_some())
}

/// The id of a job as a task: its number, and what nobody guesses who does not have the key. It is
/// the same after a restart.
fn id(job: u64, secret: &Hash) -> String {
    let own = hash(&format!("task {job} {}", hex(secret)));
    format!("{job}-{}", hex(&own))
}

/// A job as a task has it.
fn task(job: &Job, secret: &Hash) -> Map<String, Value> {
    let far = Far::of(job);
    let (mut updated, mut left, mut end) = (now(), Value::Null, None);
    let status = match &job.state {
        State::Ended(at, told) => {
            updated = now().saturating_sub(at.elapsed().as_secs()).max(job.at);
            left = ((updated - job.at + KEPT.as_secs()) * 1000).into();
            if told.is_error && job.is_cancelled {
                "cancelled"
            } else {
                end = Some(told.clone().result());
                "completed"
            }
        }
        State::Waits(_) | State::Runs => "working",
    };
    let doing = match job.state {
        // Its function wants a person to agree after all.
        State::Waits(_) => far.hint,
        State::Runs => Some(match (far.doing, far.share) {
            (Some(doing), Some(share)) => format!("{doing}, {:.0} %", share * 100.0),
            (Some(doing), None) => doing,
            (None, _) => far.what,
        }),
        State::Ended(..) => far.why,
    };
    let [soon, late] = AGAIN_MS;
    let is_long = now().saturating_sub(job.at) > LONG;
    let mut task = fields(json!({
        "taskId": id(job.number, secret),
        "status": status,
        "createdAt": time::text(job.at),
        "lastUpdatedAt": time::text(updated),
        "ttlMs": left,
        "pollIntervalMs": if is_long { late } else { soon },
    }));
    if let Some(doing) = doing {
        task.insert("statusMessage".to_owned(), doing.into());
    }
    if let Some(end) = end {
        task.insert("result".to_owned(), end.into());
    }
    task
}

impl Gate {
    /// The answer to a call that goes on as a task.
    pub(super) fn becomes_task(
        &self,
        view: &View,
        visitor: &Visitor,
        job: u64,
    ) -> Option<Map<String, Value>> {
        let job = self.jobs.get(job).filter(|_| has_them(view))?;
        let mut task = task(&job, &visitor.hash);
        // How it has ended comes with the next question only.
        task.remove("result");
        task.insert("resultType".to_owned(), "task".into());
        Some(task)
    }

    fn job_of_task(&self, whose: Whose<'_>, ask: &Ask, task: &str) -> Result<Job, Wrong> {
        let number = task
            .split('-')
            .next()
            .and_then(|number| number.parse().ok());
        let visitor = whose.visitor;
        let is_it = |job: &Job| job.asked.id == visitor.id && id(job.number, &visitor.hash) == task;
        let job = number.and_then(|number| self.jobs.get(number));
        let job = job.filter(|job| has_them(whose.view) && is_it(job));
        job.ok_or_else(|| ask.wrong(200, code::PARAMS, "There is no such task."))
    }

    /// Says how far a task is, and at its end what the call would have answered.
    pub(super) fn task(
        &self,
        whose: Whose<'_>,
        ask: &Ask,
        name: &str,
    ) -> Result<Map<String, Value>, Wrong> {
        let job = self.job_of_task(whose, ask, name)?;
        Ok(task(&seen(job, whose.view), &whose.visitor.hash))
    }

    /// Ends a task as soon as it can.
    pub(super) fn cancel_task(
        &self,
        whose: Whose<'_>,
        ask: &Ask,
        name: &str,
    ) -> Result<Map<String, Value>, Wrong> {
        let job = self.job_of_task(whose, ask, name)?;
        let cancelled = self
            .jobs
            .cancel(job.number, &whose.visitor.id, Instant::now());
        if let Some((job, true)) = cancelled {
            let why = "the agent has taken it back";
            self.write_job(whose.core, whose.runner, &job, None, why);
        }
        Ok(Map::new())
    }
}
