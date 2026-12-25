//! The way back of a deleted world: its folder lies in the entry, whole, and moves back.

use std::fs;

use serde_json::{Value, json};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::super::worlds::extra::{self, Extra, alone};
use super::Way;

pub const WAY: Way = Way {
    kind: "world",
    check,
    back,
};

/// The name of the world's folder while it is kept.
pub const KEPT: &str = "world";

/// Taken back by moving the folder [`KEPT`] of the entry to where the world was.
pub fn world(extra: &Extra) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({
            "name": extra.name,
            "id": extra.id,
            "folder": extra.folder,
            "environment": extra.environment,
            "loaded": extra.world.is_some(),
        }),
    }
}

fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    let name = data["name"].as_str().unwrap_or_default();
    if !call.view.rights.may_touch(name) {
        let why = format!("Your key may not touch the world {name} any more.");
        return Err(Stop::Refused(why));
    }
    Ok(None)
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let _alone = alone()?;
    let text = |name: &str| data[name].as_str().unwrap_or_default().to_owned();
    let environment = data["environment"].as_u64();
    let extra = Extra {
        name: text("name"),
        id: text("id"),
        folder: text("folder").into(),
        world: None,
        environment: environment.and_then(|kind| u32::try_from(kind).ok()),
    };
    let to = extra::server()?.join(&extra.folder);
    if let Some(above) = to.parent() {
        let made = fs::create_dir_all(above);
        made.map_err(|error| Stop::Failed(format!("{}: {error}.", above.display())))?;
    }
    let from = call.gate.undos.folder(undo.number).join(KEPT);
    extra::move_folder(call, &extra.id, &from, &to)?;
    if data["loaded"] != true {
        return Ok(None);
    }
    // From here on the world is back, whatever else happens.
    let loaded = extra::load(call, &extra);
    Ok(loaded.err().map(|why| {
        let why = why.why();
        format!("The world is back on the disk, but not loaded: worlds.load loads it. {why}")
    }))
}
