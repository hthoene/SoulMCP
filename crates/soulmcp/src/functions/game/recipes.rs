//! The recipes of the server, also those of data packs and plugins.

use std::collections::BTreeMap;

use soulkit_api::record;
use soulkit_server::sdk::abi::recipes::{
    Recipe as Raw, RecipeIngredient, choice_kind, recipe_type,
};
use soulkit_server::sdk::{ItemStack, Result, raw};

use super::super::places::{plain, short};
use super::super::strangers::clean;

const TICKS_A_SECOND: f64 = 20.0;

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
fn accepted(choices: impl Iterator<Item = (u32, String)>) -> String {
    let choices = choices.map(|(kind, key)| match kind {
        choice_kind::TAG => format!("#{}", plain(&key)),
        choice_kind::STACK => clean(&key),
        _ => plain(&key),
    });
    choices.collect::<Vec<_>>().join(" or ")
}

/// Copies a recipe.
#[allow(
    unsafe_code,
    reason = "the SDK has safe functions to make a recipe, but none to read one"
)]
fn copy(raw: &Raw) -> Recipe {
    let text = |text: soulkit_server::sdk::abi::Str| {
        // SAFETY: the texts and lists of the record are valid during the call that lends it, and
        // everything is copied here.
        unsafe { text.to_str() }.unwrap_or_default().to_owned()
    };
    let ingredient = |one: &RecipeIngredient| {
        // SAFETY: as above.
        let choices = unsafe { one.choices.as_slice() }.iter();
        accepted(choices.map(|choice| (choice.kind, text(choice.key))))
    };
    // SAFETY: as above.
    let (rows, letters, needs) = unsafe {
        (
            raw.pattern.as_slice(),
            raw.keys.as_slice(),
            raw.ingredients.as_slice(),
        )
    };
    let rows: Vec<_> = rows.iter().map(|row| text(*row)).collect();
    let letters = letters.iter().map(|key| {
        let letter = char::from_u32(key.symbol).unwrap_or('?');
        (letter.to_string(), ingredient(&key.ingredient))
    });
    let letters: BTreeMap<_, _> = letters.collect();
    let needs = needs.iter().map(ingredient);
    let needs: Vec<_> = needs.filter(|one| !one.is_empty()).collect();

    // The server makes a new item for each call; it is ours and goes with this value.
    let made = ItemStack::from_handle(raw.result);
    let kind = made.kind().ok().and_then(|kind| kind.name().ok());
    let count = made.count().ok();
    let at = match raw.recipe_type {
        recipe_type::SHAPED | recipe_type::SHAPELESS | recipe_type::TRANSMUTE => "crafting-table",
        recipe_type::SMELTING => "smelting",
        recipe_type::BLASTING => "blasting",
        recipe_type::SMOKING => "smoking",
        recipe_type::CAMPFIRE_COOKING => "campfire",
        recipe_type::STONECUTTING => "stonecutter",
        recipe_type::SMITHING_TRANSFORM | recipe_type::SMITHING_TRIM => "smithing-table",
        recipe_type::BREWING => "brewing",
        _ => "special",
    };
    let ticks = f64::from(raw.cooking_time);
    Recipe {
        id: plain(&text(raw.key)),
        at: at.to_owned(),
        makes: kind.map(|kind| plain(&kind)).filter(|kind| kind != "air"),
        count: count.unwrap_or(1).max(1),
        rows: Some(rows).filter(|rows| !rows.is_empty()),
        letters: Some(letters).filter(|letters| !letters.is_empty()),
        needs: Some(needs).filter(|needs| !needs.is_empty()),
        seconds: (ticks > 0.0).then(|| short(ticks / TICKS_A_SECOND)),
    }
}

/// Every recipe.
pub fn all() -> Result<Vec<Recipe>> {
    let mut all = Vec::new();
    for id in raw::strings(raw::recipes::list)? {
        // One that is gone in between is left out.
        let _ = raw::recipes::info(&id, &mut |recipe| all.push(copy(recipe)));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ingredient_says_what_it_accepts() {
        let choices = [
            (choice_kind::ITEM, "minecraft:coal".to_owned()),
            (choice_kind::TAG, "minecraft:logs".to_owned()),
            (choice_kind::ITEM, "shop:coin".to_owned()),
        ];
        assert_eq!(accepted(choices.into_iter()), "coal or #logs or shop:coin");
    }
}
