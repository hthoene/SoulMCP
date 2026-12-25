//! Our own functions for agents: a file each, in the folder of its group. What a function takes and
//! answers are records; name, schema, right, check and log come from there.
//!
//! A new function is a file with an [`Own`], and its name in the group.

#[cfg(feature = "invented")]
mod invented;
mod jobs;
mod me;
mod places;
mod players;
mod server;
mod tick;
mod world;
mod worlds;

use soulkit_api::tools::{Tool, json};
use soulkit_api::{Fields, Unknown, Value as _};
use soulkit_server::sdk::calls::Data;
use soulmcp_core::gate::Call;
use soulmcp_core::register::Source;
use soulmcp_core::told::{Done, Picture, Stop};

/// A function of ours.
trait Own {
    type Input: Fields;
    type Output: Fields;

    /// What it says of itself. Input and output come from the types.
    fn tool() -> Tool;

    /// Runs on a thread of our own.
    fn run(call: &Call<'_>, input: Self::Input) -> Result<Reply<Self::Output>, Stop>;
}

/// What a function of ours answers: its record, and a picture if there is something to see.
struct Reply<T> {
    answer: T,
    picture: Option<Picture>,
}

impl<T> From<T> for Reply<T> {
    fn from(answer: T) -> Self {
        let picture = None;
        Self { answer, picture }
    }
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
                let Reply { answer, picture } = F::run(call, input)?;
                let data = json::from_data(answer.into_data());
                Ok(Done { data, picture })
            },
        }
    }
}

const ALL: &[&[Entry]] = &[
    me::GROUP,
    jobs::GROUP,
    players::GROUP,
    server::GROUP,
    world::GROUP,
    worlds::GROUP,
];

/// All of them, for the register.
pub fn source() -> Source {
    let tools = ALL.iter().flat_map(|group| *group);
    let tools = tools.map(|entry| (entry.tool)());
    #[cfg(feature = "invented")]
    let tools = tools.chain(invented::tools());
    Source {
        tools: tools.collect(),
        ..Source::default()
    }
}

/// Runs one of ours.
pub fn run(call: &Call<'_>) -> Result<Done, Stop> {
    #[cfg(feature = "invented")]
    if let Some(answer) = invented::run(call) {
        return answer;
    }
    let mut all = ALL.iter().flat_map(|group| *group);
    let entry = all.find(|entry| (entry.tool)().name == call.function.tool.name);
    let entry = entry.ok_or_else(|| Stop::Failed("The function is gone.".to_owned()))?;
    (entry.run)(call, &call.input)
}
