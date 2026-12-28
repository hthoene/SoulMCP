use soulkit::arguments;
use soulkit::command::kind::{Coordinates, OneWorld};
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Required};
use soulkit::message::Message;
use soulkit::pos::BlockPos;
use soulmcp_core::area::Area;
use soulmcp_core::core::Change;

use super::super::{KeyName, SOULMCP};
use super::change;
use crate::{Command, SoulMcp};

const OFF: &str = "off";

/// A loaded world by the name server owners use, or none.
#[derive(Clone, Copy, Debug)]
struct WorldOrOff;

impl Kind<SoulMcp> for WorldOrOff {
    type Value = Option<String>;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulMcp>) -> Result<Self::Value, Fault> {
        if text == OFF {
            return Ok(None);
        }
        let id = Kind::<SoulMcp>::parse(&OneWorld, text, caller)?;
        let all = caller.worlds();
        let world = all.iter().find(|world| world.id == id);
        Ok(Some(world.map_or(id, |world| world.usual(&all))))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        let all = caller.worlds();
        for world in &all {
            offers.add(&world.usual(&all));
        }
        offers.add(OFF);
    }

    fn explain(&self) -> Message {
        Message::new("kind.area-world")
    }
}

arguments! {
    struct Input for SoulMcp {
        key: String = Required(KeyName),
        world: Option<String> = Required(WorldOrOff),
        from: Option<BlockPos> = Optional(Coordinates),
        to: Option<BlockPos> = Optional(Coordinates),
    }
}

/// Where it is, for people.
pub fn place(area: &Area) -> Message {
    let corner = |[x, y, z]: [i32; 3]| Message::text(format!("{x} {y} {z}"));
    let place = Message::new("key.place").arg(corner(area.from));
    place.arg(corner(area.to)).arg(area.world.as_str())
}

pub const COMMAND: Command = Command::new(&["key area"], "soulmcp.key.area", |given, call| {
    let input = Input::read(given)?;
    let Some(world) = input.world else {
        return Ok(change(call, input.key, Change::Area(None), |name| {
            Message::new("key.has-no-area").arg(name)
        }));
    };
    let (Some(from), Some(to)) = (input.from, input.to) else {
        let line = Message::new("key.area-needs-corners");
        return Err(line.arg(call.own().key_name(&input.key)).arg(world).into());
    };
    let area = Area::new(&world, [from.x, from.y, from.z], [to.x, to.y, to.z]);
    let area = area.ok_or_else(|| Message::new("key.area-too-far"))?;
    let place = place(&area);
    Ok(change(call, input.key, Change::Area(Some(area)), move |name| {
        Message::new("key.has-area").arg(name).arg(place)
    }))
})
.within(&SOULMCP)
.text("key.area")
.takes(Input::PARAMS);
