//! What the server knows of one block, item, kind of entity, biome or enchantment.

use std::collections::BTreeMap;

use soulkit_api::tools::json;
use soulkit_server::sdk::abi::data::{
    block_state_flag, block_type_flag, entity_type_flag, item_type_flag, mob_category,
    push_reaction,
};
use soulkit_server::sdk::calls::Data;
use soulkit_server::sdk::{
    BlockState, Key, Result, block_type, item_type, raw, registry_entries, registry_entry,
    registry_tags, tag_entries,
};

use super::super::names::english;
use super::super::places::plain;

pub type Facts = BTreeMap<String, Data>;

/// The names of the flags that are set.
fn flags(set: u32, names: &[(u32, &str)]) -> impl Iterator<Item = Data> {
    let names = names.iter().filter(move |(flag, _)| set & flag != 0);
    names
        .map(|(_, name)| Data::from(*name))
        .collect::<Vec<_>>()
        .into_iter()
}

fn number(number: f32) -> Data {
    // Through text: 0.6 is not 0.6000000238.
    Data::Float(number.to_string().parse().unwrap_or_default())
}

fn list(texts: impl IntoIterator<Item = String>) -> Data {
    Data::List(texts.into_iter().map(Data::Text).collect())
}

/// The fields of an entry that the data packs or the server itself describe.
fn described(registry: &str, id: &str) -> Facts {
    let text = registry_entry(registry, id).unwrap_or_default();
    match serde_json::from_str(&text).map(json::to_data) {
        Ok(Ok(Data::Fields(fields))) => fields,
        _ => Facts::new(),
    }
}

/// The tags an entry is in.
fn tags(registry: &str, id: &str) -> Result<Data> {
    let mut tags = registry_tags(registry)?;
    tags.retain(|tag| {
        let entries = tag_entries(registry, tag).unwrap_or_default();
        entries.iter().any(|entry| entry == id)
    });
    tags.sort();
    Ok(list(tags.iter().map(|tag| plain(tag))))
}

/// The values each property of a block can have.
fn properties(first: u32, count: u32) -> Facts {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for state in first..first.saturating_add(count) {
        for (name, value) in BlockState(state).properties().unwrap_or_default() {
            let values = all.entry(name).or_default();
            if !values.contains(&value) {
                values.push(value);
            }
        }
    }
    all.into_iter()
        .map(|(name, values)| (name, list(values)))
        .collect()
}

fn block(id: &str) -> Result<Facts> {
    let block = block_type(Key::of(id)?)?;
    let state = raw::data::block_state_info(block.default_state)?;
    let mut facts = described("minecraft:block", id);
    let mut put = |name: &str, fact: Data| facts.insert(name.to_owned(), fact);
    let states = properties(block.first_state, block.state_count);
    if !states.is_empty() {
        put("properties", Data::Fields(states));
        put(
            "default",
            plain(&BlockState(block.default_state).text()?).into(),
        );
    }
    if block.hardness < 0.0 {
        put("unbreakable", true.into());
    } else {
        put("hardness", number(block.hardness));
    }
    put("blast-resistance", number(block.blast_resistance));
    if state.light_emission > 0 {
        put("light", i64::from(state.light_emission).into());
    }
    let piston = match state.push_reaction {
        push_reaction::DESTROY => "breaks",
        push_reaction::BLOCK => "does not move",
        push_reaction::PUSH_ONLY => "can only be pushed",
        _ => "moves",
    };
    put("piston", piston.into());
    let own = [
        (block_type_flag::AIR, "air"),
        (block_type_flag::SOLID, "solid"),
        (block_type_flag::OCCLUDING, "full-and-opaque"),
        (block_type_flag::BURNABLE, "burns"),
        (block_type_flag::GRAVITY, "falls"),
        (block_type_flag::BLOCK_ENTITY, "holds-data"),
        (block_type_flag::REPLACEABLE, "replaceable"),
        (block_type_flag::LIQUID, "liquid"),
        (block_type_flag::ITEM, "has-item"),
        (block_type_flag::INTERACTABLE, "can-be-used"),
    ];
    let more = [
        (block_state_flag::RANDOM_TICKS, "random-ticks"),
        (
            block_state_flag::REQUIRES_TOOL,
            "drops-only-with-right-tool",
        ),
        (block_state_flag::SIGNAL_SOURCE, "gives-redstone-signal"),
        (block_state_flag::ANALOG_OUTPUT, "read-by-comparator"),
    ];
    let is = flags(block.flags, &own).chain(flags(state.flags, &more));
    put("is", Data::List(is.collect()));
    Ok(facts)
}

/// The names in a list of a data pack: one, several, or those of a tag.
fn named(entries: Option<&Data>, registry: &str) -> Vec<String> {
    match entries {
        Some(Data::Text(one)) => match one.strip_prefix('#') {
            Some(tag) => tag_entries(registry, tag).unwrap_or_default(),
            None => vec![one.clone()],
        },
        Some(Data::List(all)) => {
            let each = all.iter();
            each.flat_map(|one| named(Some(one), registry)).collect()
        }
        _ => Vec::new(),
    }
}

/// The enchantments that fit on an item.
fn enchantments(id: &str) -> Result<Vec<String>> {
    let mut fitting = registry_entries("minecraft:enchantment")?;
    fitting.retain(|enchantment| {
        let facts = described("minecraft:enchantment", enchantment);
        let items = named(facts.get("supported_items"), "minecraft:item");
        items.iter().any(|item| item == id)
    });
    fitting.sort();
    Ok(fitting.iter().map(|one| plain(one)).collect())
}

fn item(id: &str) -> Result<Facts> {
    let item = item_type(Key::of(id)?)?;
    let mut facts = described("minecraft:item", id);
    let mut put = |name: &str, fact: Data| facts.insert(name.to_owned(), fact);
    put("stack", i64::from(item.max_stack_size).into());
    if item.max_damage > 0 {
        put("durability", i64::from(item.max_damage).into());
    }
    let rarity = ["common", "uncommon", "rare", "epic"];
    let rarity = usize::try_from(item.rarity)
        .ok()
        .and_then(|place| rarity.get(place));
    put("rarity", rarity.copied().unwrap_or("unknown").into());
    if let Ok(block) = BlockState(item.block_state).kind().and_then(Key::name) {
        put("places-block", plain(&block).into());
    }
    let slots = [
        "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
    ];
    if let Some(slot) = usize::try_from(item.equip_slot)
        .ok()
        .and_then(|place| slots.get(place))
    {
        put("worn-on", (*slot).into());
    }
    let is = [
        (item_type_flag::EDIBLE, "food"),
        (item_type_flag::RECORD, "music-disc"),
        (item_type_flag::COMPOSTABLE, "compostable"),
    ];
    put("is", Data::List(flags(item.flags, &is).collect()));
    let fitting = enchantments(id)?;
    if !fitting.is_empty() {
        put("enchantments", list(fitting));
    }
    Ok(facts)
}

fn entity(id: &str) -> Result<Facts> {
    let entity = raw::data::entity_type(Key::of(id)?.raw())?;
    let mut facts = described("minecraft:entity_type", id);
    let mut put = |name: &str, fact: Data| facts.insert(name.to_owned(), fact);
    let category = match entity.category {
        mob_category::MONSTER => "monster",
        mob_category::CREATURE => "creature",
        mob_category::AMBIENT => "ambient",
        mob_category::AXOLOTLS => "axolotls",
        mob_category::UNDERGROUND_WATER_CREATURE => "underground-water-creature",
        mob_category::WATER_CREATURE => "water-creature",
        mob_category::WATER_AMBIENT => "water-ambient",
        _ => "other",
    };
    put("category", category.into());
    put("width", number(entity.width));
    put("height", number(entity.height));
    let is = [
        (entity_type_flag::FIRE_IMMUNE, "immune-to-fire"),
        (entity_type_flag::SUMMONABLE, "can-be-summoned"),
    ];
    put("is", Data::List(flags(entity.flags, &is).collect()));
    Ok(facts)
}

/// Everything about an entry of a registry.
pub fn about(registry: &str, id: &str) -> Result<Facts> {
    let mut facts = match registry {
        "minecraft:block" => block(id)?,
        "minecraft:item" => item(id)?,
        "minecraft:entity_type" => entity(id)?,
        _ => described(registry, id),
    };
    // How a biome is made is long and helps nobody; the description only names the enchantment.
    for left_out in ["features", "carvers", "description"] {
        facts.remove(left_out);
    }
    facts.insert("tags".to_owned(), tags(registry, id)?);
    if let Some(name) = english(registry, id) {
        facts.insert("called".to_owned(), name.into());
    }
    let facts = facts.into_iter();
    Ok(facts.map(|(name, fact)| (name, shortened(fact))).collect())
}

/// Without the name space of the game, which says nothing and costs words.
fn shortened(fact: Data) -> Data {
    match fact {
        Data::Text(text) => Data::Text(match text.strip_prefix("#minecraft:") {
            Some(tag) => format!("#{tag}"),
            None => plain(&text),
        }),
        Data::Float(number) if number.fract().abs() > 0.0 => {
            Data::Float((number * 10_000.0).round() / 10_000.0)
        }
        Data::List(all) => Data::List(all.into_iter().map(shortened).collect()),
        Data::Fields(all) => {
            let all = all.into_iter();
            Data::Fields(
                all.map(|(name, fact)| (plain(&name), shortened(fact)))
                    .collect(),
            )
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_short() {
        let json = serde_json::json!({
            "minecraft:max_health": 20.0,
            "speed": 0.230_000_004_172_325_13,
            "items": ["#minecraft:swords", "minecraft:mace", "shop:coin"],
        });
        let facts = shortened(json::to_data(json).unwrap());
        assert_eq!(
            json::from_data(facts),
            serde_json::json!({
                "max_health": 20.0,
                "speed": 0.23,
                "items": ["#swords", "mace", "shop:coin"],
            })
        );
        assert_eq!(number(0.6), Data::Float(0.6));
    }
}
