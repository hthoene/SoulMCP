use soulkit::uuid;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::data::entity_type_flag;
use soulkit_server::sdk::nbt::Nbt;
use soulkit_server::sdk::{BlockPos, Key, Text, Uuid, Vec3, raw};
use soulmcp_core::core::random;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::New;

use super::super::names::exactly;
use super::super::places::{find, is_inside, plain};
use super::super::tick::{failed, in_chunk};
use super::super::undo;
use super::super::voice::clean;
use super::super::{Own, Reply};

/// More than 24 in one place crush one another.
const MOST: u32 = 20;
/// Entities around the place, from which on there are no more.
const CROWD: usize = 200;
const AROUND: f64 = 32.0;
const LETTERS: usize = 64;
/// Those that destroy what is there, about which a person is asked.
const WILD: [&str; 12] = [
    "creeper",
    "dragon_fireball",
    "end_crystal",
    "ender_dragon",
    "fireball",
    "lightning_bolt",
    "small_fireball",
    "tnt",
    "tnt_minecart",
    "warden",
    "wither",
    "wither_skull",
];
/// Those that are nothing without more than a kind, or run commands.
const NEVER: [&str; 7] = [
    "block_display",
    "command_block_minecart",
    "falling_block",
    "item",
    "item_display",
    "spawner_minecart",
    "text_display",
];

record! {
    /// What to spawn where.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// The kind, such as `cow`.
        kind: String,
        /// The block they stand in. It needs room for them; nobody looks for that.
        position: BlockPos,
        /// How many, up to 20.
        count: u32 = 1,
        /// A name above them, which everybody can read.
        name: Option<String>,
    }
}

record! {
    /// What is there now.
    pub struct Answer {
        /// The world.
        world: String,
        /// Their kind.
        kind: String,
        /// Their ids, for entities.change and entities.remove.
        ids: Vec<String>,
        /// The number with which undo.run removes them again.
        undo: Option<u64>,
    }
}

pub struct Spawn;

fn kind(input: &Input) -> Result<(String, Key), Stop> {
    let id = exactly("minecraft:entity_type", &input.kind, "kind of entity")?;
    let name = plain(&id);
    let kind = Key::of(&id).map_err(failed)?;
    let about = raw::data::entity_type(kind.raw()).map_err(failed)?;
    if about.flags & entity_type_flag::SUMMONABLE == 0 || NEVER.contains(&name.as_str()) {
        return Err(Stop::Refused(format!("{name} cannot be spawned this way.")));
    }
    Ok((name, kind))
}

impl Own for Spawn {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Spawns animals, monsters, armor stands and the like. undo.run removes them again. A person \
            has to agree to those that destroy blocks.";
        Tool::change("entities.spawn", text)
            .title("Spawn animals or monsters")
            .undo()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let at = input.position;
        is_inside(world, at)?;
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
        let (kind, _) = kind(input)?;
        if !(1..=MOST).contains(&input.count) {
            return Err(Stop::Refused(format!(
                "count goes from 1 to {MOST}: more in one place crush one another."
            )));
        }
        let text = format!(
            "Spawn {} {kind} at {} {} {} in {name}.",
            input.count, at.x, at.y, at.z
        );
        let mut question = Question::from(text);
        if let Some(name) = &input.name {
            question = question.with_words(&clean(name, "name", LETTERS)?);
        }
        if WILD.contains(&kind.as_str()) {
            question.text += " It can destroy what is around it.";
            return Err(Stop::Ask(question));
        }
        Ok(Some(question))
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let ((kind, key), at) = (kind(&input)?, input.position);
        call.keeps_to_area(&name, [at.x, at.y, at.z])?;
        let title = input.name.as_deref();
        let title = title.map(|name| clean(name, "name", LETTERS)).transpose()?;
        let id = |_| {
            let bytes = random::<16>().map_err(|why| Stop::Failed(why.key.to_owned()))?;
            Ok(uuid_of(bytes))
        };
        let ids = (0..input.count).map(id).collect::<Result<Vec<_>, Stop>>()?;
        let written: Vec<_> = ids.iter().map(|id| uuid::write(id.to_u128())).collect();
        let kept = call.can_undo(New {
            about: format!(
                "Spawned in {name} at {} {} {}: {} {kind}.",
                at.x, at.y, at.z, input.count
            ),
            how: undo::spawned(&name, at, &written),
            kept_bytes: None,
        })?;
        let there = in_chunk(call, world, at, move |ctx, world| {
            let pos = Vec3 {
                x: f64::from(at.x) + 0.5,
                y: f64::from(at.y),
                z: f64::from(at.z) + 0.5,
            };
            let near = world
                .entities_near(pos, AROUND, Key::NONE)
                .map_err(failed)?;
            if near.len() >= CROWD {
                return Err(Stop::Refused(format!(
                    "There are {} entities within {AROUND} blocks already.",
                    near.len()
                )));
            }
            let mut there = Vec::new();
            for id in ids {
                let Nbt::IntArray(parts) = Nbt::uuid(id) else {
                    continue;
                };
                let parts: Vec<_> = parts.iter().map(i32::to_string).collect();
                let data = format!("{{UUID:[I;{}]}}", parts.join(","));
                match world.spawn(key, pos, 0.0, 0.0, &data) {
                    Ok(id) => there.push(id),
                    Err(error) if there.is_empty() => return Err(failed(error)),
                    // What is there already is told.
                    Err(_) => break,
                }
                if let Some(title) = &title {
                    // Who is gone at once needs no name.
                    let _ = ctx.entity(id).set_name(&Text::plain(title));
                }
            }
            Ok(there)
        })?;
        let answer = Answer {
            world: name,
            kind,
            ids: there.iter().map(|id| uuid::write(id.to_u128())).collect(),
            undo: Some(kept.has_happened()),
        };
        Ok(answer.into())
    }
}

/// An id as the game makes them, version 4.
fn uuid_of(bytes: [u8; 16]) -> Uuid {
    let id = u128::from_be_bytes(bytes);
    let id = id & !(0xf << 76) | (4 << 76);
    Uuid::from_u128(id & !(3 << 62) | (2 << 62))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_like_those_of_the_game() {
        let id = uuid::write(uuid_of([0xff; 16]).to_u128());
        assert_eq!(id, "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }
}
