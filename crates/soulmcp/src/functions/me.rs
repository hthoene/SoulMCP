use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulmcp_core::gate::Call;
use soulmcp_core::key::Confirm;
use soulmcp_core::lock::Lock;
use soulmcp_core::told::Stop;

use super::{Entry, Own, Reply};

pub const GROUP: &[Entry] = &[Entry::of::<Me>()];

record! {
    /// What a key may use.
    pub struct Limits {
        /// Calls a minute.
        calls_a_minute: u32,
        /// Calls at the same time.
        calls_at_once: u32,
        /// Jobs that run at the same time.
        jobs_at_once: u32,
        /// Pictures a minute.
        pictures_a_minute: u32,
        /// Questions to people that wait at the same time.
        questions: u32,
        /// Megabytes of files it writes in a day.
        files_mb_a_day: u32,
    }
}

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
        /// Whether it sees passwords and other secrets as they are.
        sees_secrets: bool,
        /// What it may use; 0 means no limit.
        limits: Limits,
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
        let asks = match key.asks() {
            Confirm::Danger => "what is dangerous",
            Confirm::All => "each change",
            Confirm::AfterForeignText => {
                "what is dangerous, and each change within half an hour after reading text of players"
            }
            Confirm::Never => "nothing",
        };
        let (own, all) = (key.limits(), &call.settings().limits);
        let limits = Limits {
            calls_a_minute: own.calls_a_minute.unwrap_or(all.calls_a_minute),
            calls_at_once: own.calls_at_once.unwrap_or(all.calls_at_once),
            jobs_at_once: own.jobs_at_once.unwrap_or(all.jobs_at_once),
            pictures_a_minute: own.pictures_a_minute.unwrap_or(all.pictures_a_minute),
            questions: own.questions.unwrap_or(all.questions),
            files_mb_a_day: own.files_mb_a_day.unwrap_or(all.files_mb_a_day),
        };
        let answer = Answer {
            name: key.name.clone(),
            level: key.level.clone(),
            functions,
            asks: asks.to_owned(),
            worlds: key.worlds.clone(),
            sees_private: view.rights.sees_private(),
            sees_secrets: view.is_lifted(Lock::Secrets),
            limits,
        };
        Ok(answer.into())
    }
}
