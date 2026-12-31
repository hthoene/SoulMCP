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
    AT_START, Change, Coming, KIND, Pack, Written, asked, change, for_start, kept, may_change,
    name_of,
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
    /// Whether something in it, now or before, is only read at a start.
    is_for_start: bool,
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
        let at_start = if self.is_for_start {
            format!(" {AT_START}")
        } else {
            String::new()
        };
        let text = format!("{text}{at_start} {}", self.pack.effect());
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
    Ok(Plan {
        is_for_start: data["start"] == true || for_start(pack.files.keys()),
        pack,
        was,
        room,
    })
}

fn back(call: &Call<'_>, undo: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let Plan {
        pack,
        was,
        is_for_start,
        room,
    } = plan(call, data)?;
    let comes = if was {
        let folder = kept(call, undo.number);
        // A copy, so that the entry has it still if the server cannot read it.
        Some(Coming::new(&pack, |to| {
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
            own: Written::default(),
            named: room.numbers(),
        },
    )?;
    Ok(is_for_start.then(|| AT_START.to_owned()))
}
