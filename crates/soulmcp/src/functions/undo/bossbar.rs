//! The way back of a boss bar: the one from before, or none.

use serde_json::{Value, json};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, New, Undo};

use super::super::bossbars::Bar;
use super::super::tick::failed;
use super::Way;

pub const WAY: Way = Way {
    kind: "bossbar",
    check: |_, _| Ok(None),
    back,
};

/// Taken back by putting this bar there, or by taking away the one that is.
pub fn bossbar(id: &str, before: Option<&Bar>) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({ "id": id, "bar": before }),
    }
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let id = data["id"].as_str().unwrap_or_default();
    let before: Option<Bar> = serde_json::from_value(data["bar"].clone())
        .map_err(|error| Stop::Failed(format!("What was kept: {error}.")))?;
    let now = Bar::now(id).map_err(failed)?;
    let kept = call.can_undo(New {
        about: format!("Taken back: {}", undo.new.about),
        how: bossbar(id, now.as_ref()),
        kept_bytes: None,
    })?;
    Bar::put(id, before.as_ref()).map_err(failed)?;
    kept.has_happened();
    Ok(None)
}
