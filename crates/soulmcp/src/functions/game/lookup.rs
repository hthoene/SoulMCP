use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::registry_entries;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::super::places::plain;
use super::super::tick::failed;
use super::super::{Own, Reply};
use super::facts::{Facts, about};
use super::recipes::{Recipe, all};

/// Names that are told.
const MOST_NAMES: usize = 100;
/// Recipes that are told in full.
const MOST_RECIPES: usize = 12;

record! {
    /// What to look up.
    pub struct Input {
        /// `block`, `item`, `recipe`, `entity`, `biome` or `enchantment`.
        kind: String,
        /// The name in English or a part of it, such as `iron sword`. Of a recipe: the item.
        name: String,
    }
}

record! {
    /// What there is.
    pub struct Answer {
        /// How many names fit.
        total: u32,
        /// The names, the best first, up to 100.
        names: Vec<String>,
        /// Everything about the first name, if it is exactly this one or the only one.
        about: Option<Facts>,
        /// The recipes that make it.
        recipes: Option<Vec<Recipe>>,
    }
}

pub struct Lookup;

/// The words of a name, however it is written.
fn words(name: &str) -> Vec<String> {
    let name = name.trim().to_lowercase();
    let name = name.strip_prefix("minecraft:").unwrap_or(&name);
    let words = name.split([' ', '_', '-']);
    words
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// How far a name is from what was asked for, 0 if it is exactly that; `None` if it does not fit.
fn distance(name: &str, words: &[String]) -> Option<usize> {
    let path = name.split_once(':').map_or(name, |(_, path)| path);
    let whole = words.join("_");
    if whole == name || whole == path {
        return Some(0);
    }
    let fits = words.iter().all(|word| name.contains(word.as_str()));
    fits.then_some(name.len())
}

fn recipes(words: &[String]) -> Result<Answer, Stop> {
    let all = all().map_err(failed)?;
    let made = |recipe: &Recipe| {
        let by_result = recipe
            .makes
            .as_deref()
            .and_then(|made| distance(made, words));
        by_result
            .into_iter()
            .chain(distance(&recipe.id, words))
            .min()
    };
    let fitting = all.into_iter().filter_map(|one| Some((made(&one)?, one)));
    let mut fitting: Vec<_> = fitting.collect();
    fitting.sort_by(|(far, one), (other_far, other)| {
        far.cmp(other_far).then_with(|| one.id.cmp(&other.id))
    });
    let total = u32::try_from(fitting.len()).unwrap_or(u32::MAX);
    let names = fitting
        .iter()
        .take(MOST_NAMES)
        .map(|(_, one)| one.id.clone());
    let names = names.collect();
    let is_exact = fitting.first().is_some_and(|(far, _)| *far == 0);
    if is_exact {
        fitting.retain(|(far, _)| *far == 0);
    }
    fitting.truncate(MOST_RECIPES);
    Ok(Answer {
        total,
        names,
        about: None,
        recipes: Some(fitting.into_iter().map(|(_, one)| one).collect()),
    })
}

impl Own for Lookup {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "Looks something up in this version of the game: how to craft an item, which \
            enchantments fit on it, names and properties of blocks, items, entities, biomes and \
            enchantments. Also what data packs have added.";
        Tool::read("game.lookup", text).title("Look up in the game")
    }

    fn run(_: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let words = words(&input.name);
        let registry = match input.kind.as_str() {
            "recipe" => return Ok(recipes(&words)?.into()),
            "block" => "minecraft:block",
            "item" => "minecraft:item",
            "entity" => "minecraft:entity_type",
            "biome" => "minecraft:worldgen/biome",
            "enchantment" => "minecraft:enchantment",
            other => {
                return Err(Stop::Refused(format!(
                    "kind is block, item, recipe, entity, biome or enchantment, not {other}."
                )));
            }
        };
        let all = registry_entries(registry).map_err(failed)?;
        let fitting = all.into_iter().filter_map(|id| {
            let name = plain(&id);
            Some((distance(&name, &words)?, name, id))
        });
        let mut fitting: Vec<_> = fitting.collect();
        fitting.sort();
        let only = match &fitting[..] {
            [(0, _, id), ..] | [(_, _, id)] => Some(id),
            _ => None,
        };
        let about = only.map(|id| about(registry, id)).transpose();
        let answer = Answer {
            total: u32::try_from(fitting.len()).unwrap_or(u32::MAX),
            about: about.map_err(failed)?,
            names: fitting
                .into_iter()
                .take(MOST_NAMES)
                .map(|(_, name, _)| name)
                .collect(),
            recipes: None,
        };
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_however_it_is_written() {
        let sword = words(" Iron Sword");
        assert_eq!(distance("iron_sword", &sword), Some(0));
        assert_eq!(
            distance("iron_sword", &words("minecraft:iron_sword")),
            Some(0)
        );
        assert_eq!(distance("shop:iron_sword", &sword), Some(0));
        assert_eq!(distance("sword_of_iron", &sword), Some(13));
        assert_eq!(distance("iron_ingot", &sword), None);
    }
}
