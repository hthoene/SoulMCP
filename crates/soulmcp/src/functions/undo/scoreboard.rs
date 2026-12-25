//! The way back of the scoreboard: each part is as it was before. What it is now is kept in turn, so
//! taking back can be taken back, too.

use std::fs;

use serde_json::{Value, json};
use soulmcp_core::gate::{Call, Kept};
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, New, Undo};

use super::super::scoreboard::Before;
use super::super::tick::failed;
use super::Way;

pub const WAY: Way = Way {
    kind: "scoreboard",
    check: |_, _| Ok(None),
    back,
};

/// The file with what was before.
const FILE: &str = "scoreboard.json";

/// Keeps how a part of the scoreboard is, before it changes.
pub fn scoreboard<'a>(
    call: &'a Call<'_>,
    about: String,
    before: &Before,
) -> Result<Kept<'a>, Stop> {
    let broken = |error: String| Stop::Failed(format!("Nothing has happened: {error}."));
    let bytes = serde_json::to_vec(before).map_err(|error| broken(error.to_string()))?;
    let kept = call.can_undo(New {
        about,
        how: How {
            kind: WAY.kind.to_owned(),
            data: json!({}),
        },
        kept_bytes: Some(bytes.len() as u64),
    })?;
    let written = fs::write(kept.folder().join(FILE), bytes);
    written.map_err(|error| broken(error.to_string()))?;
    Ok(kept)
}

fn back(call: &Call<'_>, undo: &Undo, _: &Value) -> Result<Option<String>, Stop> {
    let broken = |error: String| Stop::Failed(format!("What was kept: {error}."));
    let file = call.gate.undos.folder(undo.number).join(FILE);
    let before = fs::read(file).map_err(|error| broken(error.to_string()))?;
    let before: Before =
        serde_json::from_slice(&before).map_err(|error| broken(error.to_string()))?;
    let now = before.now()?;
    let kept = scoreboard(call, format!("Taken back: {}", undo.new.about), &now)?;
    let left = before.put();
    // Also if it broke off: what it is now can be put back.
    kept.has_happened();
    let left = left.map_err(failed)?;
    let some: Vec<_> = left.iter().take(10).map(String::as_str).collect();
    Ok((!left.is_empty()).then(|| {
        let more = left.len() - some.len();
        let more = (more > 0).then(|| format!(" and {more} more"));
        format!(
            "Not put back: {}{}",
            some.join("; "),
            more.unwrap_or_default()
        )
    }))
}
