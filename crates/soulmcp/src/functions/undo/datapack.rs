//! The way back of a changed data pack: the version from before comes back, and what is there now goes
//! into an entry of its own.

use std::collections::BTreeMap;

use serde_json::Value;
use soulmcp_core::files::Dir;
use soulmcp_core::gate::Call;
use soulmcp_core::packs::build;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::Undo;

use super::super::datapacks::change::{
    Change, Coming, KIND, Pack, asked, change, kept, may_change, name_of,
};
use super::Way;
use super::room::Room;

pub const WAY: Way = Way {
    kind: KIND,
    check: |call, data| Err(Stop::Ask(plan(call, data)?.question())),
    back,
};

struct Plan {
    pack: Pack,
    /// Whether there was one before.
    was: bool,
    room: Room,
}

impl Plan {
    fn question(&self) -> Question {
        let name = &self.pack.name;
        let text = if self.was {
            format!("The data pack {name} becomes what it was.")
        } else {
            format!("The data pack {name} goes.")
        };
        let text = format!("{text} {}", self.pack.effect());
        self.room.ask(asked(text, &self.pack))
    }
}

fn plan(call: &Call<'_>, data: &Value) -> Result<Plan, Stop> {
    may_change(call)?;
    let pack = Pack::look(name_of(data["pack"].as_str().unwrap_or_default())?)?;
    let was = data["was"] == true;
    if !was && !pack.is_there() {
        return Err(Stop::refused("The data pack is gone already."));
    }
    let room = if pack.is_there() {
        Room::new(call, &pack.name, pack.bytes)?
    } else {
        Room::default()
    };
    Ok(Plan { pack, was, room })
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let Plan { pack, was, room } = plan(call, data)?;
    let comes = if was {
        let folder = kept(call, undo.number);
        // A copy, so that the entry has it still if the server cannot read it.
        Some(Coming::new(|to| {
            build(Some(&Dir::open(&folder)?), to, &BTreeMap::new())
        })?)
    } else {
        None
    };
    let about = if was {
        format!(
            "The data pack {} was put back to what it was before.",
            pack.name
        )
    } else {
        format!("The data pack {} was taken away again.", pack.name)
    };
    let counts = if pack.is_there() {
        pack.is_on
    } else {
        data["on"] == true
    };
    change(
        call,
        Change {
            about,
            pack: &pack,
            comes,
            counts,
            ids: Vec::new(),
            named: room.numbers(),
        },
    )?;
    Ok(None)
}
