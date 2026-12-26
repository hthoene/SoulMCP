//! The way back of a block: the one from before with what it held.

use std::fs;

use serde_json::{Value, json};
use soulkit_server::sdk::{BlockPos, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, Undo};

use super::super::places::{find, plain};
use super::super::world::{State, seen, swap};
use super::Way;

pub const WAY: Way = Way {
    kind: "block",
    check: |call, data| {
        let (at, _, name) = place(call, data)?;
        let block = plain(text(data, "before"));
        let text = format!("{block} comes to {} {} {} in {name}.", at.x, at.y, at.z);
        Ok(Some(text.into()))
    },
    back,
};

/// The file with the data of the block.
pub const DATA: &str = "block.nbt";

/// Taken back by putting `before` where `now` is. Its data lie in the file [`DATA`] of the entry.
pub fn block(world: &str, at: BlockPos, before: &State, now: &str) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({
            "world": world,
            "at": [at.x, at.y, at.z],
            "before": before.block,
            "has-data": !before.data.is_empty(),
            "now": now,
        }),
    }
}

fn text<'a>(data: &'a Value, name: &str) -> &'a str {
    data[name].as_str().unwrap_or_default()
}

fn place(call: &Call<'_>, data: &Value) -> Result<(BlockPos, World, String), Stop> {
    let (world, name) = find(call, Some(text(data, "world")))?;
    let part = |axis: usize| {
        data["at"][axis]
            .as_i64()
            .and_then(|at| i32::try_from(at).ok())
    };
    let at = (part(0), part(1), part(2));
    let (Some(x), Some(y), Some(z)) = at else {
        return Err(Stop::Failed("The entry is broken.".to_owned()));
    };
    call.keeps_to_area(&name, [x, y, z])?;
    Ok((BlockPos { x, y, z }, world, name))
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let (at, world, name) = place(call, data)?;
    let now = seen(call, world, at)?;
    let kind = |block: &str| block.split('[').next().unwrap_or_default().to_owned();
    // Neighbours turn blocks, such as fences, without anybody having touched them.
    if kind(&now.block) != kind(text(data, "now")) {
        return Err(Stop::Refused(format!(
            "There is {} by now, which somebody else has put there. Nothing was done.",
            plain(&now.block)
        )));
    }
    let held = if data["has-data"] == true {
        let file = call.gate.undos.folder(undo.number).join(DATA);
        let held = fs::read(file);
        held.map_err(|error| Stop::Failed(format!("What was kept: {error}.")))?
    } else {
        Vec::new()
    };
    let before = State {
        block: text(data, "before").to_owned(),
        data: held,
    };
    swap(call, (world, &name), at, now, before)?;
    Ok(None)
}
