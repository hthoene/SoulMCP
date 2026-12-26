//! What the memory of the server is used for.

use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;

use serde_json::Value;
use soulkit_api::record;
use soulkit_server::sdk::ErrorCode;
use soulkit_server::sdk::server::{report, report_kind};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{seen, short};
use super::super::tick::failed;

/// How often it is asked for a report that is only being made, every tenth of a second.
const TRIES: u32 = 50;

record! {
    /// What the memory is used for, each in megabytes.
    pub struct Parts {
        /// All that belongs to the worlds, by world.
        worlds: BTreeMap<String, f64>,
        /// Chunks with their blocks, of all worlds.
        chunks: f64,
        /// Entities.
        entities: f64,
        /// Chests, signs and other blocks that hold something.
        block_entities: f64,
        /// Terrain that is being generated.
        generation: f64,
        /// The program itself.
        program: Option<f64>,
        /// Memory it has given back to nobody yet and will use again.
        reserve: Option<f64>,
        /// What nobody has counted: mostly plugins, those in Java with all of Java.
        other: Option<f64>,
    }
}

#[allow(clippy::cast_precision_loss, reason = "no server has 2^52 bytes")]
fn megabytes(bytes: u64) -> f64 {
    short(bytes as f64 / 1_048_576.0)
}

/// The report as this key may read it: `worlds` are the ids and the names of those it may touch.
fn told(report: &Value, worlds: &[(String, String)]) -> Parts {
    let bytes = |name: &str| report[name].as_u64().map(megabytes);
    let total = |names: &[&str]| {
        let all = names
            .iter()
            .filter_map(|name| report["totals"][*name].as_u64());
        megabytes(all.sum())
    };
    let rows = report["worlds"].as_array().into_iter().flatten();
    let rows = rows.filter_map(|row| {
        let id = row["dimension"].as_str()?;
        let (_, name) = worlds.iter().find(|(own, _)| own == id)?;
        let parts = row.as_object()?.iter();
        let parts = parts.filter(|(part, _)| part.ends_with("_bytes"));
        let bytes = parts.filter_map(|(_, bytes)| bytes.as_u64()).sum();
        Some((name.clone(), megabytes(bytes)))
    });
    Parts {
        worlds: rows.collect(),
        chunks: total(&["chunks_bytes", "chunk_stored_bytes", "chunk_packets_bytes"]),
        entities: total(&["entities_bytes"]),
        block_entities: total(&["block_entities_bytes"]),
        generation: total(&["generation_state_bytes", "generation_jobs_bytes"]),
        program: bytes("program_bytes"),
        reserve: bytes("allocator_reserve_bytes"),
        other: bytes("other_bytes"),
    }
}

/// What the server has counted last. The first question has it counted.
pub fn parts(call: &Call<'_>) -> Result<Parts, Stop> {
    let mut text = report(report_kind::MEMORY);
    for _ in 0..TRIES {
        match &text {
            Err(error) if error.code() == ErrorCode::NotFound => {}
            _ => break,
        }
        call.go_on()?;
        thread::sleep(Duration::from_millis(100));
        text = report(report_kind::MEMORY);
    }
    let report = serde_json::from_str(&text.map_err(failed)?);
    let report = report.map_err(|error| {
        Stop::Failed(format!("The report of the server cannot be read: {error}"))
    })?;
    let worlds = seen(call).into_iter();
    let worlds = worlds.filter_map(|(world, name)| Some((world.dimension().ok()?, name)));
    Ok(told(&report, &worlds.collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn memory_names_only_worlds_the_key_may_touch() {
        let row = |id: &str| json!({ "dimension": id, "chunks_bytes": 3 << 20, "entities_bytes": 1 << 20, "generation_jobs": 7 });
        let report = json!({
            "program_bytes": 8 << 20, "other_bytes": null, "allocator_reserve_bytes": 1 << 19,
            "totals": { "chunks_bytes": 6 << 20, "entities_bytes": 2 << 20 },
            "worlds": [row("minecraft:overworld"), row("soul:hidden")],
        });
        let worlds = [("minecraft:overworld".to_owned(), "world".to_owned())];
        let parts = told(&report, &worlds);
        assert_eq!(parts.worlds, BTreeMap::from([("world".to_owned(), 4.0)]));
        let rest = (
            parts.chunks,
            parts.entities,
            parts.program,
            parts.reserve,
            parts.other,
        );
        assert_eq!(rest, (6.0, 2.0, Some(8.0), Some(0.5), None));
    }
}
