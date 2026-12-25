//! Our own functions for agents: a file each, in the folder of its group. What a function takes and
//! answers are records; name, schema, right, check and log come from there.
//!
//! A new function is a file with an [`Own`], and its name in the group.

mod jobs;
mod me;

use soulkit_api::tools::{Tool, json};
use soulkit_api::{Fields, Unknown, Value as _};
use soulkit_server::sdk::calls::Data;
use soulmcp_core::gate::Call;
use soulmcp_core::register::Source;
use soulmcp_core::told::{Done, Stop};

/// A function of ours.
trait Own {
    type Input: Fields;
    type Output: Fields;

    /// What it says of itself. Input and output come from the types.
    fn tool() -> Tool;

    /// Runs on a thread of our own.
    fn run(call: &Call<'_>, input: Self::Input) -> Result<Self::Output, Stop>;
}

/// A function in the list of its group.
pub struct Entry {
    tool: fn() -> Tool,
    run: fn(&Call<'_>, &Data) -> Result<Done, Stop>,
}

impl Entry {
    const fn of<F: Own>() -> Self {
        Self {
            tool: || F::tool().of::<F::Input, F::Output>(),
            run: |call, input| {
                let input = F::Input::read(input, Unknown::Refused);
                let input = input.map_err(|wrong| Stop::Refused(wrong.to_string()))?;
                let data = json::from_data(F::run(call, input)?.into_data());
                Ok(data.into())
            },
        }
    }
}

const ALL: &[&[Entry]] = &[me::GROUP, jobs::GROUP];

/// All of them, for the register.
pub fn source() -> Source {
    let tools = ALL.iter().flat_map(|group| *group);
    Source {
        tools: tools.map(|entry| (entry.tool)()).collect(),
        ..Source::default()
    }
}

/// Runs one of ours.
pub fn run(call: &Call<'_>) -> Result<Done, Stop> {
    let mut all = ALL.iter().flat_map(|group| *group);
    let entry = all.find(|entry| (entry.tool)().name == call.function.tool.name);
    let entry = entry.ok_or_else(|| Stop::Failed("The function is gone.".to_owned()))?;
    (entry.run)(call, &call.input)
}
