use std::collections::BTreeMap;

use soulkit::uuid;
use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::entities::EntityInfo;
use soulkit_server::sdk::{BlockPos, Key, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{at, find, plain};
use super::super::strangers::{Quote, clean, letters};
use super::super::tick::look;
use super::super::{Own, Reply};
use super::all;

/// Names that are read in one look at the world.
const BATCH: usize = 500;
const PLAYER: &str = "minecraft:player";

record! {
    /// Which entities.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// Only this kind, such as `cow` or `minecraft:item`.
        kind: Option<String>,
        /// Only those with this text in their name, such as pets.
        name: Option<String>,
        /// Only those around this place.
        around: Option<BlockPos>,
        /// How many blocks around it.
        radius: u32 = 32,
        /// How many, up to 200.
        limit: u32 = 50,
        /// Go on after this one: `next` of the answer before.
        after: Option<String>,
    }
}

record! {
    /// An entity.
    pub struct One {
        /// Its UUID, which commands take as well.
        id: String,
        /// Its kind.
        kind: String,
        /// Where it is.
        position: BlockPos,
        /// The name somebody has given it.
        name: Option<Quote>,
    }
}

record! {
    /// The entities in loaded chunks, without players.
    pub struct Answer {
        /// The world.
        world: String,
        /// How many fit.
        total: u32,
        /// How many of each kind fit.
        kinds: BTreeMap<String, u32>,
        /// Some of them, the nearest to `around` first.
        entities: Vec<One>,
        /// If there are more: what to give as `after` for them.
        next: Option<String>,
    }
}

pub struct List;

/// The names of entities, for those that have one. Whoever is gone meanwhile has none.
fn names(call: &Call<'_>, world: World, of: &[EntityInfo]) -> Result<BTreeMap<u128, String>, Stop> {
    let mut names = BTreeMap::new();
    for batch in of.chunks(BATCH) {
        call.go_on()?;
        let ids: Vec<_> = batch.iter().map(|one| one.uuid).collect();
        names.extend(look(call, world, move |ctx, _| {
            let named = ids.into_iter();
            let named = named.filter_map(|id| Some((id.to_u128(), ctx.entity(id).name().ok()?)));
            Ok(named.collect::<Vec<_>>())
        })?);
    }
    Ok(names)
}

impl Own for List {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Entities such as animals, monsters, dropped items and armor stands: how many of \
            each kind, and where they are. By kind, area or name. Only in loaded chunks; players \
            are in players.list.";
        Tool::read("entities.list", text).title("Entities").long()
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let kind = input
            .kind
            .as_deref()
            .map(|kind| match kind.split_once(':') {
                Some(_) => kind.to_owned(),
                None => format!("minecraft:{kind}"),
            });
        let mut found = look(call, world, move |ctx, _| all(ctx, world))?;

        let mut kinds: BTreeMap<u32, String> = BTreeMap::new();
        for one in &found {
            let of = || Key::from_raw(one.kind).name().unwrap_or_default();
            kinds.entry(one.kind).or_insert_with(of);
        }
        let near = input.around.map(|around| {
            let middle = [around.x, around.y, around.z].map(|at| f64::from(at) + 0.5);
            let radius = f64::from(input.radius);
            (middle, radius * radius)
        });
        let distance = |one: &EntityInfo| {
            near.map_or(0.0, |([x, y, z], _)| {
                (one.pos.x - x).powi(2) + (one.pos.y - y).powi(2) + (one.pos.z - z).powi(2)
            })
        };
        found.retain(|one| {
            let own = kinds.get(&one.kind).map_or("", String::as_str);
            own != PLAYER
                && kind.as_deref().is_none_or(|kind| kind == own)
                && near.is_none_or(|(_, radius)| distance(one) <= radius)
        });
        let mut known = BTreeMap::new();
        if let Some(part) = &input.name {
            let part = part.to_lowercase();
            known = names(call, world, &found)?;
            known.retain(|_, name| {
                *name = clean(&letters(name));
                name.to_lowercase().contains(&part)
            });
            found.retain(|one| known.contains_key(&one.uuid.to_u128()));
        }
        found.sort_by(|one, other| {
            let order = distance(one).total_cmp(&distance(other));
            order.then_with(|| one.uuid.to_u128().cmp(&other.uuid.to_u128()))
        });

        let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
        let mut counts = BTreeMap::new();
        for one in &found {
            let kind = kinds.get(&one.kind).map_or("", String::as_str);
            *counts.entry(plain(kind)).or_insert(0) += 1;
        }
        if let Some(after) = &input.after {
            let place = found
                .iter()
                .position(|one| uuid::write(one.uuid.to_u128()) == *after);
            let place = place.ok_or_else(|| {
                Stop::refused(
                    "The entity in `after` is gone or moved away. Begin again without it.",
                )
            })?;
            found.drain(..=place);
        }
        let limit = input.limit.clamp(1, 200) as usize;
        let is_more = found.len() > limit;
        found.truncate(limit);
        if input.name.is_none() {
            known = names(call, world, &found)?;
            for name in known.values_mut() {
                *name = letters(name);
            }
        }
        let entities = found.into_iter().map(|one| One {
            id: uuid::write(one.uuid.to_u128()),
            kind: plain(kinds.get(&one.kind).map_or("", String::as_str)),
            position: at(one.pos),
            name: known
                .get(&one.uuid.to_u128())
                .map(|name| Quote::new(call, "name of an entity", name)),
        });
        let entities: Vec<_> = entities.collect();
        let next = entities
            .last()
            .filter(|_| is_more)
            .map(|last| last.id.clone());
        let answer = Answer {
            world: name,
            total,
            kinds: counts,
            entities,
            next,
        };
        Ok(answer.into())
    }
}
