use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::key::Confirm;
use soulmcp_core::told::Stop;

use super::{Entry, Own, Reply};

pub const GROUP: &[Entry] = &[Entry::of::<Me>()];

record! {
    /// Who the agent is here.
    pub struct Answer {
        /// The name of the key.
        name: String,
        /// The level its rights begin with.
        level: String,
        /// How many functions it has, by group.
        functions: BTreeMap<String, u32>,
        /// What a person has to agree to first.
        asks: String,
        /// The only worlds it may touch; missing for all.
        worlds: Option<Vec<String>>,
        /// Whether it sees private data such as addresses of players.
        sees_private: bool,
        /// Calls a minute; 0 for no limit.
        calls_a_minute: u32,
    }
}

struct Me;

impl Own for Me {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What your key may do here, and what a person has to agree to first.";
        Tool::read("me", text).title("Own rights")
    }

    fn run(call: &Call<'_>, (): ()) -> Result<Reply<Answer>, Stop> {
        let (view, key) = (call.view, &call.view.key);
        let mut functions = BTreeMap::new();
        for function in view.functions() {
            *functions.entry(function.group().to_owned()).or_default() += 1;
        }
        let asks = match key.confirm {
            Confirm::Danger => "what is dangerous",
            Confirm::All => "each change",
            Confirm::AfterForeignText => {
                "what is dangerous, and each change within half an hour after reading text of players"
            }
            Confirm::Never => "nothing",
        };
        let answer = Answer {
            name: key.name.clone(),
            level: key.level.clone(),
            functions,
            asks: asks.to_owned(),
            worlds: key.worlds.clone(),
            sees_private: view.rights.sees_private(),
            calls_a_minute: call.calls_a_minute(),
        };
        Ok(answer.into())
    }
}
