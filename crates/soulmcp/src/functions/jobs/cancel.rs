use std::time::Duration;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::{Own, Reply};
use super::{Answer, unknown};

/// How long it may take until the job has stopped, before the answer says that it has not yet.
const PATIENCE: Duration = Duration::from_secs(5);

record! {
    /// Which job.
    pub struct Input {
        /// Its number.
        job: u64,
    }
}

pub struct Cancel;

impl Own for Cancel {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Cancels a job of yours: stops work that still runs, such as a backup, after the \
            step it is in, or takes back a call that waits for a person. What has happened by then \
            stays.";
        Tool::change("jobs.cancel", text).title("Cancel a job")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        call.cancel_job(input.job).ok_or_else(unknown)?;
        super::wait(call, input.job, PATIENCE)
    }
}
