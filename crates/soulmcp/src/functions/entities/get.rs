use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::abi::entities::prop;
use soulkit_server::sdk::nbt::{Compound, Nbt};
use soulkit_server::sdk::{BlockPos, Key, Value, raw};
use soulkit_server::who;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::{block, find, plain, short};
use super::super::strangers::Quote;
use super::super::tick::{failed, look};
use super::super::world::{Stack, stack};
use super::super::writing::{self, letters};
use super::super::{Own, Reply};
use super::{PLAYER, id_of, no_such};

/// Items and texts that are told.
const MOST: usize = 54;
const MOST_TEXTS: usize = 30;

record! {
    /// Which entity.
    pub struct Input {
        /// The world it is in; without it the main world.
        world: Option<String>,
        /// Its id, such as entities.list tells.
        id: String,
    }
}

record! {
    /// An effect.
    pub struct Effect {
        /// Its name.
        name: String,
        /// Its level, from 1.
        level: i64,
        /// How long it stays; without it for ever.
        seconds: Option<i64>,
    }
}

record! {
    /// The entity.
    pub struct Answer {
        /// The world.
        world: String,
        /// Its id.
        id: String,
        /// Its kind.
        kind: String,
        /// Where it is.
        position: BlockPos,
        /// The name somebody has given it.
        name: Option<Quote>,
        /// Its health.
        health: Option<f64>,
        /// The most it can have.
        max_health: Option<f64>,
        /// Who owns it, if it is tame.
        owner: Option<String>,
        /// What is so about it: `baby`, `tame`, `no-ai`, `silent`, `glowing`, `invulnerable`,
        /// `no-gravity`, `persistent`, `leashed`, `sitting`.
        is: Vec<String>,
        /// What it does as work, such as a villager.
        work: Option<String>,
        /// The effects on it.
        effects: Vec<Effect>,
        /// What it wears and holds: by `head`, `chest`, `legs`, `feet`, `body`, `mainhand`, `offhand`.
        wears: BTreeMap<String, Stack>,
        /// What it carries or is, such as a dropped item.
        items: Vec<Stack>,
        /// Items that are too many to tell.
        more_items: u32,
        /// What players have written on its things or on it.
        texts: Vec<Quote>,
        /// Attributes that somebody has changed, for entities.change.
        attributes: BTreeMap<String, f64>,
        /// The ids of those that ride it.
        riders: Vec<String>,
    }
}

pub struct Get;

fn number(data: &Compound, name: &str) -> Option<i64> {
    data.get(name).and_then(Nbt::as_i64)
}

/// The owner of a tame animal, or whoever has thrown something.
fn owner(data: &Compound) -> Option<String> {
    let id = data.get("Owner")?.as_uuid()?.to_u128();
    Some(who::name(id).unwrap_or_else(|| soulkit::uuid::write(id)))
}

/// What is so about an entity, in words.
fn is(data: &Compound) -> Vec<String> {
    let flags = [
        ("NoAI", "no-ai"),
        ("Silent", "silent"),
        ("Glowing", "glowing"),
        ("Invulnerable", "invulnerable"),
        ("NoGravity", "no-gravity"),
        ("PersistenceRequired", "persistent"),
        ("Tame", "tame"),
        ("Sitting", "sitting"),
        ("IsBaby", "baby"),
    ];
    let flags = flags
        .iter()
        .filter(|(name, _)| number(data, name) > Some(0));
    let mut is: Vec<_> = flags.map(|(_, word)| *word).collect();
    if number(data, "Age") < Some(0) && data.get("Age").is_some() && data.get("Item").is_none() {
        is.push("baby");
    }
    if data.get("Owner").is_some() && data.get("Health").is_some() && !is.contains(&"tame") {
        is.push("tame");
    }
    if data.get("leash").is_some() {
        is.push("leashed");
    }
    is.sort_unstable();
    is.into_iter().map(str::to_owned).collect()
}

fn effects(data: &Compound) -> Vec<Effect> {
    let all = data.get("active_effects").and_then(Nbt::as_list);
    let all = all.unwrap_or_default().iter().filter_map(|one| {
        let one = one.as_compound()?;
        let ticks = number(one, "duration").unwrap_or_default();
        Some(Effect {
            name: plain(one.get("id")?.as_str()?),
            level: number(one, "amplifier").unwrap_or_default() + 1,
            seconds: (ticks >= 0).then_some(ticks / 20),
        })
    });
    all.collect()
}

/// The base values that are written down: those that are not what each of the kind has.
fn attributes(data: &Compound) -> BTreeMap<String, f64> {
    let all = data.get("attributes").and_then(Nbt::as_list);
    let all = all.unwrap_or_default().iter().filter_map(|one| {
        let one = one.as_compound()?;
        let base = one.get("base")?.as_f64()?;
        Some((
            plain(one.get("id")?.as_str()?),
            (base * 1000.0).round() / 1000.0,
        ))
    });
    all.collect()
}

fn worn(data: &Compound) -> BTreeMap<String, &Compound> {
    let Some(all) = data.get("equipment").and_then(Nbt::as_compound) else {
        return BTreeMap::new();
    };
    let slots = [
        "head", "chest", "legs", "feet", "body", "mainhand", "offhand", "saddle",
    ];
    let slots = slots
        .iter()
        .filter_map(|slot| Some(((*slot).to_owned(), all.get(slot)?.as_compound()?)));
    slots.collect()
}

fn items(data: &Compound) -> Vec<&Compound> {
    let many = ["Items", "Inventory"].iter();
    let many = many.filter_map(|name| data.get(name)?.as_list()).flatten();
    let one = ["Item", "item"].iter().filter_map(|name| data.get(name));
    many.chain(one).filter_map(Nbt::as_compound).collect()
}

/// What is written on it and on all it has.
fn texts(data: &Compound, items: &[&Compound]) -> Vec<writing::Written> {
    let mut found = Vec::new();
    if let Some(text) = data
        .get("text")
        .map(letters)
        .filter(|text| !text.is_empty())
    {
        let on = "text that floats there";
        found.push(writing::Written { on, text });
    }
    for item in items {
        // As if it lay in a chest.
        let chest = Compound::new().with("Items", vec![Nbt::from((*item).clone())]);
        found.extend(writing::all(&chest));
    }
    found
}

impl Own for Get {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Everything about one animal, such as a wolf or a villager: who owns it, its health, effects and \
            attributes, what it wears and carries. entities.list finds its id.";
        Tool::read("entities.get", text).title("Look at an animal")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let id = id_of(&input.id)?;
        let seen = look(call, world, move |ctx, _| {
            let Ok(kind) = raw::entities::kind(ctx, id) else {
                return Ok(None);
            };
            if Key::of(PLAYER).is_ok_and(|player| player.raw() == kind) {
                return Ok(Some((kind, Vec::new(), None)));
            }
            let most = match ctx.entity(id).get(prop::MAX_HEALTH) {
                Ok(Value::None) | Err(_) => None,
                Ok(value) => value.as_f64(),
            };
            Ok(Some((kind, raw::entities::nbt_bytes(ctx, id)?, most)))
        })?;
        let (kind, data, max_health) = seen.ok_or_else(|| no_such(&input.id, &name))?;
        let kind = Key::from_raw(kind).name().map_err(failed)?;
        if kind == PLAYER {
            return Err(Stop::refused(
                "This is a player. players.get tells of them.",
            ));
        }
        let data = Compound::from_bytes(&data).map_err(failed)?;
        let place = data.get("Pos").and_then(Nbt::as_list).unwrap_or_default();
        let along = |axis: usize| place.get(axis).and_then(Nbt::as_f64).map_or(0, block);
        let (worn, carried) = (worn(&data), items(&data));
        let things: Vec<_> = worn.values().chain(&carried).copied().collect();
        let quote = |one: writing::Written| Quote::new(call, one.on, &one.text);
        let texts = texts(&data, &things).into_iter().take(MOST_TEXTS);
        let riders = data.get("Passengers").and_then(Nbt::as_list);
        let riders = riders.unwrap_or_default().iter().filter_map(|one| {
            let id = one.as_compound()?.get("UUID")?.as_uuid()?;
            Some(soulkit::uuid::write(id.to_u128()))
        });
        let work = data.get("VillagerData").and_then(Nbt::as_compound);
        let work = work.and_then(|work| Some(plain(work.get("profession")?.as_str()?)));
        let more = carried.len().saturating_sub(MOST);
        let answer = Answer {
            world: name,
            id: soulkit::uuid::write(id.to_u128()),
            kind: plain(&kind),
            position: BlockPos {
                x: along(0),
                y: along(1),
                z: along(2),
            },
            name: data
                .get("CustomName")
                .map(|name| Quote::new(call, "name of an entity", &letters(name))),
            health: data.get("Health").and_then(Nbt::as_f64).map(short),
            max_health: max_health.map(short),
            owner: owner(&data),
            is: is(&data),
            work: work.filter(|work| work != "none"),
            effects: effects(&data),
            wears: worn
                .iter()
                .filter_map(|(slot, item)| Some((slot.clone(), stack(call, item)?)))
                .collect(),
            items: carried
                .iter()
                .take(MOST)
                .filter_map(|item| stack(call, item))
                .collect(),
            more_items: u32::try_from(more).unwrap_or(u32::MAX),
            texts: texts.map(quote).collect(),
            attributes: attributes(&data),
            riders: riders.collect(),
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tame_young_wolf_is_known_as_such() {
        let armor = Compound::new().with("id", "minecraft:wolf_armor");
        let slow = Compound::new()
            .with("id", "minecraft:slowness")
            .with("amplifier", 1_i8)
            .with("duration", -1);
        let wolf = Compound::new()
            .with("Owner", Nbt::IntArray(vec![0, 0, 0, 7]))
            .with("Health", 8.0_f32)
            .with("Age", -200)
            .with("NoAI", 1_i8)
            .with("Silent", 0_i8)
            .with("active_effects", vec![Nbt::from(slow)])
            .with("equipment", Compound::new().with("body", armor));
        assert_eq!(is(&wolf), ["baby", "no-ai", "tame"]);
        let effects = effects(&wolf);
        assert_eq!((effects[0].level, effects[0].seconds), (2, None));
        assert!(worn(&wolf).contains_key("body"));
    }

    #[test]
    fn a_floating_text_and_a_named_item_are_read() {
        let named = Compound::new().with("minecraft:custom_name", "Obey");
        let item = Compound::new().with("components", named);
        let data = Compound::new().with("text", "Hello").with("item", item);
        let texts: Vec<_> = texts(&data, &items(&data))
            .into_iter()
            .map(|one| one.text)
            .collect();
        assert_eq!(texts, ["Hello", "Obey"]);
    }
}
