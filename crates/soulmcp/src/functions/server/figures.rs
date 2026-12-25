//! How much of the machine the server takes. Every function that tells of it asks here, so that
//! two of them never say different things.

use std::thread;
use std::time::Duration;

use soulkit_api::record;
use soulkit_server::sdk::server::{Resources, resources};
use soulmcp_core::told::Stop;

use super::super::places::short;
use super::super::tick::failed;

record! {
    /// Memory of the server.
    pub struct Memory {
        /// What it has now.
        used_mb: Option<u64>,
        /// What it may have at most; missing if nobody limits it.
        limit_mb: Option<u64>,
        /// Which memory that is.
        counts: String,
    }
}

record! {
    /// Processor cores of the server.
    pub struct Cores {
        /// How many are busy, on average over 5 seconds: 1.5 is one and a half.
        used: Option<f64>,
        /// How many it may use.
        limit: Option<f64>,
    }
}

/// Memory and processor. The server measures from the first question on, which comes when agents can
/// connect; right after that the figures take a second.
pub fn figures() -> Result<(Memory, Cores), Stop> {
    let mut now = resources().map_err(failed)?;
    for _ in 0..15 {
        if now.memory_used.is_some() && now.cpu_used.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
        now = resources().map_err(failed)?;
    }
    let Resources {
        memory_used,
        memory_limit,
        cpu_used,
        cpu_cores,
    } = now;
    let megabytes = |bytes: u64| bytes / 1_048_576;
    let memory = Memory {
        used_mb: memory_used.map(megabytes),
        limit_mb: memory_limit.map(megabytes),
        counts: "RAM of the whole server process: worlds, plugins and Java together".to_owned(),
    };
    let cores = Cores {
        used: cpu_used.map(short),
        limit: cpu_cores.map(short),
    };
    Ok((memory, cores))
}
