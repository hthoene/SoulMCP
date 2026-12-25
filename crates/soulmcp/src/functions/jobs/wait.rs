use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::{Tool, json};
use soulkit_server::sdk::calls::Data;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};

record! {
    /// Which job.
    pub struct Input {
        /// Its number.
        job: u64,
        /// Seconds to wait at most, up to 50.
        seconds: u32 = 50,
    }
}

record! {
    /// How far a job is.
    pub struct Answer {
        /// Its number.
        job: u64,
        /// `waiting for a person`, `running`, `done` or `not done`.
        state: String,
        /// What the function has answered.
        result: Option<Data>,
        /// Why it was not done.
        why: Option<String>,
        /// What to do now.
        hint: Option<String>,
    }
}

pub struct Wait;

impl Own for Wait {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Waits until a job of yours has ended, and answers what came of it. Call it again \
            while the job still waits or runs.";
        Tool::read("jobs.wait", text).title("Wait for a job").long()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let time = Duration::from_secs(input.seconds.min(50).into());
        let far = call.wait_job(input.job, time);
        let far = far
            .ok_or_else(|| Stop::refused("You have no such job. Results are kept for an hour."))?;
        let answer = Answer {
            job: far.job,
            state: far.state.to_owned(),
            result: far.answer.and_then(|answer| json::to_data(answer).ok()),
            why: far.why,
            hint: far.hint.map(str::to_owned),
        };
        Ok(answer.into())
    }
}
