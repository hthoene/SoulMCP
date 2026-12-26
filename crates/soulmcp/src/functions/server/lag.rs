use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::ErrorCode;
use soulkit_server::sdk::server::{report, report_kind, start_lag};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::places::seen;
use super::super::tick::{Awake, failed};
use super::super::{Own, Reply};
use crate::heard;

/// How long the server may take for its report after the time is over.
const PATIENCE: Duration = Duration::from_secs(15);

record! {
    /// How long, and how much to tell.
    pub struct Input {
        /// Seconds to measure, 1 to 60. What happens seldom needs longer.
        seconds: u32 = 10,
        /// Rows of each kind, up to 50.
        limit: u32 = 8,
    }
}

record! {
    /// What takes time.
    pub struct Part {
        /// What it is, such as `minecraft:cow`, `hopper`, a world or a plugin.
        name: String,
        /// Milliseconds of each tick.
        ms: f64,
        /// Its share of the time of a tick in percent. Worlds tick side by side, so that all together
        /// can be more than 100.
        percent: f64,
    }
}

record! {
    /// A chunk that takes time.
    pub struct Place {
        /// Its world.
        world: String,
        /// The x of its middle, in blocks.
        x: i32,
        /// The z of its middle, in blocks.
        z: i32,
        /// Milliseconds of each tick.
        ms: f64,
        /// Its share of the time of a tick in percent.
        percent: f64,
    }
}

record! {
    /// What was measured.
    pub struct Answer {
        /// How long it was measured.
        seconds: f64,
        /// Milliseconds of a tick on average. Above 50 the server falls behind.
        average_ms: f64,
        /// Ticks a second; 20 is all there is.
        ticks_a_second: f64,
        /// The worlds, the most time first, as in all lists here.
        worlds: Vec<Part>,
        /// The places.
        chunks: Vec<Place>,
        /// The kinds of entities.
        entities: Vec<Part>,
        /// The kinds of blocks, redstone among them.
        blocks: Vec<Part>,
        /// The plugins.
        plugins: Vec<Part>,
    }
}

pub struct Lag;

/// The report of the measurement with this number, which has ended.
fn finished(number: u64) -> Result<Value, Stop> {
    let text = match report(report_kind::LAG) {
        Ok(text) => text,
        Err(error) if error.code() == ErrorCode::NotFound => String::from("{}"),
        Err(error) => return Err(failed(error)),
    };
    let report: Value = serde_json::from_str(&text).map_err(|error| {
        Stop::Failed(format!("The report of the server cannot be read: {error}"))
    })?;
    if report["number"].as_u64() != Some(number) {
        return Err(Stop::Failed(
            "The server has no report of it: a world was unloaded just then. Measure again."
                .to_owned(),
        ));
    }
    Ok(report)
}

/// The rows of a kind.
fn rows<'a>(report: &'a Value, kind: &str) -> impl Iterator<Item = &'a Value> {
    report["rankings"][kind].as_array().into_iter().flatten()
}

/// A number of a row, with as much behind the dot as tells something.
fn number(row: &Value, name: &str) -> f64 {
    (row[name].as_f64().unwrap_or_default() * 100.0).round() / 100.0
}

fn part(row: &Value) -> Part {
    Part {
        name: hide::line(row["name"].as_str().unwrap_or_default(), 100),
        ms: number(row, "millis_per_tick"),
        percent: number(row, "percent"),
    }
}

/// The report as this key may read it: `worlds` are the ids and the names of those it may touch.
fn told(report: &Value, worlds: &[(String, String)], most: usize) -> Answer {
    let world = |id: &str| {
        let mut worlds = worlds.iter();
        worlds
            .find(|(own, _)| own == id)
            .map(|(_, name)| name.clone())
    };
    let parts = |kind| rows(report, kind).take(most).map(part).collect();
    let of_worlds = rows(report, "worlds").filter_map(|row| {
        let name = row["name"].as_str()?;
        // It stands there without the namespace of the game.
        let name = world(name).or_else(|| world(&format!("minecraft:{name}")))?;
        Some(Part { name, ..part(row) })
    });
    let chunks = rows(report, "chunks").filter_map(|row| {
        let chunk = &row["chunk"];
        let middle = |name: &str| {
            let at = chunk[name].as_i64().and_then(|at| i32::try_from(at).ok());
            at.map(|at| at.saturating_mul(16).saturating_add(8))
        };
        Some(Place {
            world: world(chunk["dimension"].as_str()?)?,
            x: middle("x")?,
            z: middle("z")?,
            ms: number(row, "millis_per_tick"),
            percent: number(row, "percent"),
        })
    });
    Answer {
        seconds: number(report, "seconds"),
        average_ms: number(report, "mspt"),
        ticks_a_second: number(report, "tps"),
        worlds: of_worlds.take(most).collect(),
        chunks: chunks.take(most).collect(),
        entities: parts("entities"),
        blocks: parts("blocks"),
        plugins: parts("plugins"),
    }
}

impl Own for Lag {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Why the server lags, stutters or freezes: measures for some seconds and says what takes the \
            time of the ticks: worlds, chunks with their place, kinds of entities, blocks and plugins. \
            Measure while it is slow.";
        Tool::read("server.lag", text)
            .title("What takes the time of the ticks")
            .long()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let seconds = input.seconds;
        if !(1..=60).contains(&seconds) {
            return Err(Stop::refused("seconds has to be from 1 to 60."));
        }
        let busy = "Somebody measures already, and the server has one measurement at a time. Try again in a minute.";
        let _awake = Awake::hold()?;
        let number =
            start_lag(Duration::from_secs(seconds.into())).map_err(|error| match error.code() {
                ErrorCode::Limit => Stop::refused(busy),
                ErrorCode::Denied => Stop::refused(
                    "The server does not allow it: commands.blocked in its soulshale.toml has the \
                     command for that, soulshale lag.",
                ),
                _ => failed(error),
            })?;
        let start = Instant::now();
        let end = start + Duration::from_secs(seconds.into()) + PATIENCE;
        let report = loop {
            // A measurement goes on without us and hurts nobody.
            call.go_on()?;
            if heard::has_measured(number) {
                break finished(number)?;
            }
            if Instant::now() > end {
                return Err(Stop::Failed(
                    "The server has not told what it has measured: it hangs.".to_owned(),
                ));
            }
            let share = start.elapsed().as_secs_f64() / f64::from(seconds);
            call.is_at(Some(share.min(1.0)), "the ticks are measured");
            thread::sleep(Duration::from_millis(200));
        };
        let worlds = seen(call).into_iter();
        let worlds = worlds.filter_map(|(world, name)| Some((world.dimension().ok()?, name)));
        let worlds: Vec<_> = worlds.collect();
        let most = input.limit.clamp(1, 50) as usize;
        Ok(told(&report, &worlds, most).into())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_report_names_only_worlds_the_key_may_touch() {
        let chunk = |world: &str| {
            json!({ "name": "?", "millis_per_tick": 1.2345, "percent": 40.0, "count": 9,
                "chunk": { "dimension": world, "x": -2, "z": 3 }, "details": ["secret: 1"] })
        };
        let row = |name: &str| json!({ "name": name, "millis_per_tick": 2.0, "percent": 50.0 });
        let report = json!({
            "schema": 1, "uptime_millis": 5, "seconds": 10.0, "ticks": 200, "mspt": 3.0, "tps": 20.0,
            "rankings": {
                "chunks": [chunk("soul:hidden"), chunk("minecraft:overworld")],
                "worlds": [row("soul:hidden"), row("overworld")],
                "entities": [row("minecraft:cow"), row("minecraft:pig")],
            },
        });
        let worlds = [("minecraft:overworld".to_owned(), "world".to_owned())];
        let answer = told(&report, &worlds, 1);
        let chunks: Vec<_> = answer
            .chunks
            .iter()
            .map(|one| (one.world.as_str(), one.x, one.z))
            .collect();
        assert_eq!(chunks, [("world", -24, 56)]);
        assert_eq!(
            (answer.worlds.len(), answer.worlds[0].name.as_str()),
            (1, "world")
        );
        assert_eq!((answer.entities.len(), answer.plugins.len()), (1, 0));
    }
}
