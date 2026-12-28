//! The recipes of the server, also those of data packs and plugins.

use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_server::sdk::abi::recipes::recipe_type;
use soulkit_server::sdk::{Choice, ErrorCode, Recipe as Loaded, Result};

use super::super::places::{plain, short};
use super::super::strangers::clean;

const TICKS_A_SECOND: f64 = 20.0;
const SPECIAL: &str = "special";

record! {
    /// How something is made.
    pub struct Recipe {
        /// Its name.
        id: String,
        /// Where: `crafting-table`, `smelting`, `blasting`, `smoking`, `campfire`, `stonecutter`,
        /// `smithing-table`, `brewing` or `special`, whose rule the server does not tell.
        at: String,
        /// The item it makes.
        makes: Option<String>,
        /// How many of it.
        count: u32 = 1,
        /// How the items lie, row by row; each letter stands for one in `letters`.
        rows: Option<Vec<String>>,
        /// The items of the letters.
        letters: Option<BTreeMap<String, String>>,
        /// The items it needs, in any order; `a or b` is one of them, `#logs` any in that tag. At a
        /// smithing table: template, base, addition; brewing: bottle, ingredient.
        needs: Option<Vec<String>>,
        /// How long it takes.
        seconds: Option<f64>,
    }
}

/// What an ingredient accepts, as an agent reads it.
fn accepted<'a>(choices: impl Iterator<Item = Choice<'a>>) -> String {
    let choices = choices.map(|choice| match choice {
        Choice::Tag(tag) => format!("#{}", plain(tag)),
        Choice::Item(item) => plain(item),
        Choice::Stack(stack) => clean(stack),
        // A kind of choice a later server has.
        other => clean(&format!("{other:?}")),
    });
    choices.collect::<Vec<_>>().join(" or ")
}

fn told(recipe: &Loaded) -> Recipe {
    let letters = recipe.symbols().iter();
    let letters = letters.map(|(letter, one)| (letter.to_string(), accepted(one.choices())));
    let letters: BTreeMap<_, _> = letters.collect();
    let needs = recipe.ingredients().iter();
    let needs = needs.map(|one| accepted(one.choices()));
    let needs: Vec<_> = needs.filter(|one| !one.is_empty()).collect();
    let made = recipe.result();
    let kind = made.kind().ok().and_then(|kind| kind.name().ok());
    let at = match recipe.kind() {
        recipe_type::SHAPED | recipe_type::SHAPELESS | recipe_type::TRANSMUTE => "crafting-table",
        recipe_type::SMELTING => "smelting",
        recipe_type::BLASTING => "blasting",
        recipe_type::SMOKING => "smoking",
        recipe_type::CAMPFIRE_COOKING => "campfire",
        recipe_type::STONECUTTING => "stonecutter",
        recipe_type::SMITHING_TRANSFORM | recipe_type::SMITHING_TRIM => "smithing-table",
        recipe_type::BREWING => "brewing",
        _ => SPECIAL,
    };
    let ticks = f64::from(recipe.cooking_ticks());
    Recipe {
        id: plain(recipe.key()),
        at: at.to_owned(),
        makes: kind.map(|kind| plain(&kind)).filter(|kind| kind != "air"),
        count: made.count().unwrap_or(1).max(1),
        rows: Some(recipe.rows().to_vec()).filter(|rows| !rows.is_empty()),
        letters: Some(letters).filter(|letters| !letters.is_empty()),
        needs: Some(needs).filter(|needs| !needs.is_empty()),
        seconds: (ticks > 0.0).then(|| short(ticks / TICKS_A_SECOND)),
    }
}

/// Every recipe.
pub fn all() -> Result<Vec<Recipe>> {
    let all = Loaded::all()?.into_iter();
    let all = all.filter_map(|id| match Loaded::get(&id) {
        Ok(recipe) => Some(told(&recipe)),
        // Its rule is only in the game itself: fireworks, a map that is copied.
        Err(error) if error.code() == ErrorCode::Unsupported => Some(Recipe {
            id: plain(&id),
            at: SPECIAL.to_owned(),
            makes: None,
            count: 1,
            rows: None,
            letters: None,
            needs: None,
            seconds: None,
        }),
        // One that is gone in between is left out.
        Err(_) => None,
    });
    Ok(all.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ingredient_says_what_it_accepts() {
        let choices = [
            Choice::Item("minecraft:coal"),
            Choice::Tag("minecraft:logs"),
            Choice::Item("shop:coin"),
        ];
        assert_eq!(accepted(choices.into_iter()), "coal or #logs or shop:coin");
    }
}
