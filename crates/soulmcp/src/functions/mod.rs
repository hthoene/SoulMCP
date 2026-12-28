//! Our own functions for agents: a file each, in the folder of its group. What a function takes and
//! answers are records; name, schema, right, check and log come from there.
//!
//! A new function is a file with an [`Own`], and its name in the group. Resources and prompts are in
//! [`more`], kinds of events in [`happening`].

mod advancements;
mod backups;
mod bossbars;
pub mod chat;
pub mod command;
mod config;
pub mod datapacks;
mod entities;
mod events;
mod files;
#[cfg(test)]
mod finding;
mod game;
pub mod happening;
#[cfg(feature = "invented")]
pub mod invented;
mod jobs;
mod log;
mod me;
mod more;
mod names;
pub mod operator;
pub mod pages;
pub mod places;
mod players;
pub mod plugins;
mod scoreboard;
pub mod server;
mod strangers;
mod tick;
mod undo;
pub mod voice;
mod world;
mod worlds;
mod writing;

use std::sync::{Arc, LazyLock};

use soulkit_api::tools::{Tool, json};
use soulkit_api::{Fields, Unknown, Value as _};
use soulkit_server::sdk::calls::Data;
use soulmcp_core::gate::Call;
use soulmcp_core::register::Source;
use soulmcp_core::told::{Done, Picture, Question, Stop};

/// A function of ours.
trait Own {
    type Input: Fields;
    type Output: Fields;

    /// What it says of itself. Input and output come from the types.
    fn tool() -> Tool;

    /// Looks whether the call can work, and says what exactly would happen: "Delete the world old:
    /// 812 MB, nobody is in it, kept for 30 days". A function that can ask a person fills this in.
    /// What the agent has written for others to read stands apart, in [`Question::words`], and what
    /// may be different when somebody agrees, such as who has to leave, in [`Question::facts`].
    ///
    /// It comes first in each run, so `run` need not repeat it, and also before a person is asked:
    /// what is refused here is never asked about. What it says is the question, and `None` asks with
    /// the preview, or else the title. [`Stop::Ask`] asks also where the class alone does not, such as
    /// for a change of very much; after a yes and in a preview it holds nothing up.
    fn check(_: &Call<'_>, _: &Self::Input) -> Result<Option<Question>, Stop> {
        Ok(None)
    }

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
    check: fn(&Call<'_>) -> Result<Option<Question>, Stop>,
    run: fn(&Call<'_>) -> Result<Done, Stop>,
}

fn read<T: Fields>(input: &Data) -> Result<T, Stop> {
    let input = T::read(input, Unknown::Refused);
    input.map_err(|wrong| Stop::Refused(wrong.to_string()))
}

impl Entry {
    const fn of<F: Own>() -> Self {
        Self {
            tool: || F::tool().of::<F::Input, F::Output>(),
            check: |call| F::check(call, &read(&call.input)?),
            run: |call| {
                let input = read(&call.input)?;
                let question = match F::check(call, &input) {
                    Err(Stop::Ask(question)) if call.is_confirmed || call.is_preview => {
                        Some(question)
                    }
                    checked => checked?,
                };
                if let Some(question) = &question {
                    call.still_fits(question)?;
                    call.reach(question)?;
                }
                let Reply { answer, picture } = F::run(call, input)?;
                let data = json::from_data(answer.into_data());
                Ok(Done { data, picture })
            },
        }
    }
}

const ALL: &[&[Entry]] = &[
    me::GROUP,
    advancements::GROUP,
    backups::GROUP,
    bossbars::GROUP,
    config::GROUP,
    datapacks::GROUP,
    entities::GROUP,
    events::GROUP,
    files::GROUP,
    game::GROUP,
    chat::GROUP,
    command::GROUP,
    jobs::GROUP,
    log::GROUP,
    pages::GROUP,
    players::GROUP,
    plugins::GROUP,
    scoreboard::GROUP,
    server::GROUP,
    undo::GROUP,
    world::GROUP,
    worlds::GROUP,
];

/// Each with what it says of itself, which never changes.
static OURS: LazyLock<Vec<(&Entry, Arc<Tool>)>> = LazyLock::new(|| {
    let all = ALL.iter().flat_map(|group| *group);
    all.map(|entry| (entry, Arc::new((entry.tool)()))).collect()
});

/// All of them, for the register, without what the `others` do better.
pub fn source(others: &[Source]) -> Source {
    let has_worlds = others
        .iter()
        .any(|other| other.plugin.as_deref() == Some("soulworlds"));
    let tools = OURS.iter().map(|(_, tool)| Arc::clone(tool));
    let tools =
        tools.filter(|tool| !has_worlds || !worlds::OF_SOULWORLDS.contains(&tool.name.as_str()));
    #[cfg(feature = "invented")]
    let tools = tools.chain(invented::tools().into_iter().map(Arc::new));
    Source {
        tools: tools.collect(),
        more: Arc::clone(&more::OURS),
        ..Source::default()
    }
}

/// Looks whether a call of one of ours can work, and says what would happen.
pub fn check(call: &Call<'_>) -> Result<Option<Question>, Stop> {
    entry(call).map_or(Ok(None), |entry| (entry.check)(call))
}

fn entry(call: &Call<'_>) -> Option<&'static Entry> {
    let name = &call.function.tool.name;
    let mut all = OURS.iter();
    all.find(|(_, tool)| tool.name == *name)
        .map(|(entry, _)| *entry)
}

/// Runs one of ours.
pub fn run(call: &Call<'_>) -> Result<Done, Stop> {
    let entry = entry(call).ok_or_else(|| Stop::Failed("The function is gone.".to_owned()))?;
    (entry.run)(call)
}
