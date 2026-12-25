//! Work that ends later: what takes long, and what waits for a person.

mod cancel;
mod list;
mod wait;

use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::json;
use soulkit_server::sdk::calls::Data;
use soulmcp_core::gate::{Call, Far};
use soulmcp_core::told::Stop;

use super::places::short;
use super::{Entry, Reply};

pub const GROUP: &[Entry] = &[
    Entry::of::<cancel::Cancel>(),
    Entry::of::<list::List>(),
    Entry::of::<wait::Wait>(),
];

record! {
    /// How far a job is.
    pub struct Answer {
        /// Its number.
        job: u64,
        /// What it does, or what happens after a yes.
        what: String,
        /// `waiting for a person`, `running`, `done` or `not done`.
        state: String,
        /// The share that is done, from 0 to 1, if that is known.
        done: Option<f64>,
        /// What it is doing at the moment.
        doing: Option<String>,
        /// What the function has answered.
        result: Option<Data>,
        /// Why it was not done.
        why: Option<String>,
        /// Seconds a person still has to answer; after that it is not done.
        seconds_left: Option<u64>,
        /// What to do now.
        hint: Option<String>,
    }
}

/// A share with two digits behind the point.
fn share(share: Option<f64>) -> Option<f64> {
    share.map(|share| short(share * 10.0) / 10.0)
}

/// Waits for the end of a job, at most so long, and answers how far it is.
fn wait(call: &Call<'_>, number: u64, time: Duration) -> Result<Reply<Answer>, Stop> {
    let far = call.wait_job(number, time);
    let (far, picture) = far.ok_or_else(unknown)?;
    let Far {
        job,
        what,
        state,
        doing,
        why,
        seconds_left,
        hint,
        ..
    } = far;
    let answer = Answer {
        job,
        what,
        state: state.to_owned(),
        done: share(far.share),
        doing,
        result: far.answer.and_then(|answer| json::to_data(answer).ok()),
        why,
        seconds_left,
        hint,
    };
    Ok(Reply { answer, picture })
}

fn unknown() -> Stop {
    Stop::refused("You have no such job; jobs_list shows them. Results are kept for an hour.")
}
