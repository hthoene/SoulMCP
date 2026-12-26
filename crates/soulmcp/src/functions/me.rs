use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::BlockPos;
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
        /// Blocks a call changes.
        blocks_a_call: u32,
        /// Blocks it changes within an hour.
        blocks_an_hour: u32,
    }
}

record! {
    /// A box of blocks. Both corners belong to it.
    pub struct Place {
        /// The world.
        world: String,
        /// The lowest x, y and z.
        from: BlockPos,
        /// The highest ones.
        to: BlockPos,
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
        /// The only place it may build in; missing for all of its worlds.
        area: Option<Place>,
        /// The players in the game on whose behalf it may build, with `for`.
        builds_for: Vec<String> = Vec::new(),
        /// Blocks it may still change within this hour; missing for any number.
        blocks_left: Option<u64>,
        /// Whether it sees private data such as addresses of players.
        sees_private: bool,
        /// Whether it sees passwords and other secrets as they are.
        sees_secrets: bool,
        /// What it may use; 0 means no limit.
        limits: Limits,
    }
}

struct Me;

const fn corner([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

impl Own for Me {
    type Input = ();
    type Output = Answer;

    fn tool() -> Tool {
        let text = "What your key may do here, and what a person has to agree to first. In limits 0 means no limit.";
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
            blocks_a_call: own.blocks_a_call.unwrap_or(all.blocks_a_call),
            blocks_an_hour: own.blocks_an_hour.unwrap_or(all.blocks_an_hour),
        };
        let answer = Answer {
            name: key.name.clone(),
            level: key.level.clone(),
            functions,
            asks: asks.to_owned(),
            worlds: key.worlds.clone(),
            area: key.area.as_ref().map(|area| Place {
                world: area.world.clone(),
                from: corner(area.from),
                to: corner(area.to),
            }),
            builds_for: call.trusted_by().into_iter().map(|who| who.name).collect(),
            blocks_left: call.blocks_left(),
            sees_private: view.rights.sees_private(),
            sees_secrets: view.is_lifted(Lock::Secrets),
            limits,
        };
        Ok(answer.into())
    }
}
