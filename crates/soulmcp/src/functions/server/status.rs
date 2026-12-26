use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{raw, server};
use soulmcp_core::gate::Call;
use soulmcp_core::time;
use soulmcp_core::told::Stop;

use super::super::operator::plan;
use super::super::places::{seen, short};
use super::super::strangers::Quote;
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::figures::{Cores, Memory, figures};
use super::memory::{Parts, parts};
use super::restart::{Last, last};

record! {
    /// How long ticks took.
    pub struct Window {
        /// Ticks a second; 20 is all there is, unless somebody has changed the rate.
        ticks_a_second: f64,
        /// Milliseconds of a tick on average. Above 50 the server falls behind.
        average_ms: f64,
        /// 95 of 100 ticks took at most this long.
        p95_ms: f64,
        /// The longest one.
        longest_ms: f64,
    }
}

record! {
    /// What to tell besides.
    pub struct Input {
        /// Also what the memory is used for, and by which world.
        memory_parts: bool = false,
    }
}

record! {
    /// How the server is doing.
    pub struct Answer {
        /// The version of the game.
        game: String,
        /// The program that runs it.
        software: String,
        /// Players in the game.
        players: u32,
        /// How many players it takes.
        most_players: u32,
        /// The last five seconds.
        last_5_seconds: Window,
        /// The last minute.
        last_minute: Window,
        /// The last five minutes.
        last_5_minutes: Window,
        /// Its memory.
        memory: Memory,
        /// What it is used for, in megabytes; asked for with `memory-parts`.
        memory_parts: Option<Parts>,
        /// Its share of the processor.
        cores: Cores,
        /// When the server restarts, if that is planned.
        restarts: Option<String>,
        /// The reason of that restart, which players read.
        restart_reason: Option<Quote>,
        /// The last restart agents have asked for and that has worked.
        last_restart: Option<Last>,
        /// The worlds that are loaded.
        worlds: Vec<String>,
    }
}

pub struct Status;

fn window(seconds: u32) -> Result<Window, Stop> {
    let ticks = raw::server::tick_window(seconds * 20, 0.95).map_err(failed)?;
    Ok(Window {
        ticks_a_second: short(ticks.tps),
        average_ms: short(ticks.mean),
        p95_ms: short(ticks.p95),
        longest_ms: short(ticks.max),
    })
}

impl Own for Status {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "How the server is doing: whether it keeps up, what takes its memory (RAM), processor, players and \
            worlds. Start here when something is slow; server.crowded says where many entities are.";
        Tool::read("server.status", text).title("State of the server")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let version = server::version().map_err(failed)?;
        let stats = server::stats().map_err(failed)?;
        let (memory, cores) = figures()?;
        let plan = plan().map_err(failed)?;
        let reason = plan.as_ref().map(|plan| plan.reason.as_str());
        let reason = reason.filter(|reason| !reason.is_empty());
        let answer = Answer {
            game: version.game,
            software: format!("{} {}", version.software, version.software_version),
            players: stats.online,
            most_players: stats.max_players,
            last_5_seconds: window(5)?,
            last_minute: window(60)?,
            last_5_minutes: window(300)?,
            memory,
            memory_parts: input.memory_parts.then(|| parts(call)).transpose()?,
            cores,
            restarts: plan.as_ref().map(|plan| time::text(plan.due)),
            restart_reason: reason.map(|text| Quote::new(call, "reason of the restart", text)),
            last_restart: last(),
            worlds: seen(call).into_iter().map(|(_, name)| name).collect(),
        };
        Ok(answer.into())
    }
}
