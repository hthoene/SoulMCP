use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::{Call, now};
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::share;

record! {
    /// A job.
    pub struct One {
        /// Its number, for jobs.wait and jobs.cancel.
        job: u64,
        /// The function that was called.
        function: String,
        /// What it does, or what happens after a yes.
        what: String,
        /// `waiting for a person`, `running`, `done` or `not done`.
        state: String,
        /// How many seconds ago it was called.
        seconds_ago: u64,
        /// The share that is done, from 0 to 1, if that is known.
        done: Option<f64>,
        /// What it is doing at the moment.
        doing: Option<String>,
        /// Why it was not done.
        why: Option<String>,
        /// Seconds a person still has to answer.
        seconds_left: Option<u64>,
    }
}

record! {
    /// All jobs.
    pub struct Answer {
        /// The newest first.
        jobs: Vec<One>,
    }
}

pub struct List;

impl Own for List {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Your jobs: what still runs, such as a backup, and how far it is, what waits for \
            a person, and what has ended within the last hour. jobs.wait has the results.";
        Tool::read("jobs.list", text).title("Own jobs")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let now = now();
        let jobs = call.jobs().into_iter().map(|far| One {
            job: far.job,
            function: far.function,
            what: far.what,
            state: far.state.to_owned(),
            seconds_ago: now.saturating_sub(far.at),
            done: share(far.share),
            doing: far.doing,
            why: far.why,
            seconds_left: far.seconds_left,
        });
        Ok(Answer {
            jobs: jobs.collect(),
        }
        .into())
    }
}
