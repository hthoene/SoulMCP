use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::Answer;

record! {
    /// Which job.
    pub struct Input {
        /// Its number.
        job: u64,
        /// Seconds to wait at most, up to 50.
        seconds: u32 = 50,
    }
}

pub struct Wait;

impl Own for Wait {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Waits until a job of yours has ended, and answers what came of it, or how far it \
            is. Call it again while the job still runs. What a person has to answer can take minutes: \
            the result is kept for an hour, so you need not wait for it without a break.";
        Tool::read("jobs.wait", text).title("Wait for a job")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        super::wait(
            call,
            input.job,
            Duration::from_secs(input.seconds.min(50).into()),
        )
    }
}
