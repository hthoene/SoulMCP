//! Advancements: what there is, what a player has, and giving or taking them.

mod grant;
mod list;

use std::collections::{BTreeMap, BTreeSet};

use soulkit_server::sdk::abi::Str;
use soulkit_server::sdk::abi::advancements::AdvancementInfo;
use soulkit_server::sdk::{ItemStack, Player, Result as SdkResult, Uuid, raw, translations};
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;

use super::Entry;
use super::players::{Known, in_game, world_of};
use super::strangers::letters;
use super::tick::look;

pub use grant::set;

pub const GROUP: &[Entry] = &[Entry::of::<grant::Grant>(), Entry::of::<list::List>()];

/// An advancement.
struct Advancement {
    id: String,
    /// Whether players see it. The others only give recipes or do something for a data pack.
    is_shown: bool,
    /// What they read in English, if it is one of the game.
    title: Option<String>,
    /// What they read, if a data pack has written it.
    text: Option<String>,
    criteria: Vec<String>,
    /// Of each of these lists one is needed.
    needs: Vec<Vec<String>>,
}

impl Advancement {
    /// Whether these criteria are enough.
    fn is_done(&self, obtained: &BTreeSet<String>) -> bool {
        let is_met = |any: &Vec<String>| any.iter().any(|one| obtained.contains(one));
        !self.needs.is_empty() && self.needs.iter().all(is_met)
    }
}

/// Copies an advancement.
#[allow(
    unsafe_code,
    reason = "the SDK has no safe function to read an advancement"
)]
fn copy(raw: &AdvancementInfo) -> Advancement {
    let text = |text: Str| {
        // SAFETY: the texts and lists of the record are valid during the call that lends it, and
        // everything is copied here.
        unsafe { text.to_str() }.unwrap_or_default().to_owned()
    };
    // SAFETY: as above.
    let (criteria, needs) = unsafe { (raw.criteria.as_slice(), raw.requirements.as_slice()) };
    let needs = needs.iter().map(|any| {
        // SAFETY: as above.
        let any = unsafe { any.criteria.as_slice() }.iter();
        any.map(|one| text(*one)).collect()
    });
    let shown = (raw.has_display != 0).then(|| {
        // The server makes a new item for each call; it is ours and goes here.
        drop(ItemStack::from_handle(raw.display.icon));
        (text(raw.display.title), text(raw.display.description))
    });
    Advancement {
        id: text(raw.key),
        is_shown: shown.is_some(),
        title: shown.as_ref().and_then(|(title, about)| own(title, about)),
        text: shown.and_then(|(title, about)| written(&title, &about)),
        criteria: criteria.iter().map(|one| text(*one)).collect(),
        needs: needs.collect(),
    }
}

/// The text of the game whose key this is, and nothing a data pack has put around it.
fn vanilla(json: &str) -> Option<String> {
    let text: serde_json::Value = serde_json::from_str(json).ok()?;
    translations::vanilla(text["translate"].as_str()?).ok()
}

/// The title and the description of the game's own.
fn own(title: &str, about: &str) -> Option<String> {
    let parts: Vec<_> = [title, about].into_iter().filter_map(vanilla).collect();
    (!parts.is_empty()).then(|| parts.join(": "))
}

/// The title and the description, unless they are keys of texts.
fn written(title: &str, about: &str) -> Option<String> {
    let is_key = |json: &str| json.contains("\"translate\"");
    let parts = [title, about].into_iter().filter(|json| !is_key(json));
    let parts: Vec<_> = parts.map(letters).filter(|text| !text.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(": "))
}

/// Every advancement of the server.
fn all() -> SdkResult<Vec<Advancement>> {
    let mut all = Vec::new();
    for id in raw::strings(raw::advancements::list)? {
        // One that is gone in between is left out.
        let _ = raw::advancements::info(&id, &mut |one| all.push(copy(one)));
    }
    Ok(all)
}

/// The one player of this name, who has to be in the game: of others the server has nothing at hand.
fn who(name: &str) -> Result<Known, Stop> {
    let (there, _) = in_game(&[name.to_owned()])?;
    let first = there.into_iter().next();
    first.ok_or_else(|| Stop::refused("player is empty."))
}

/// The criteria a player has, by advancement.
fn obtained(call: &Call<'_>, id: Uuid) -> Result<BTreeMap<String, BTreeSet<String>>, Stop> {
    let away = "They are in a world your key may not touch, or have just left.";
    let world = world_of(call, Player::new(id));
    let (world, _) = world.ok_or_else(|| Stop::refused(away))?;
    let records = look(call, world, move |ctx, _| ctx.player(id).records())?;
    Ok(read(&records))
}

fn read(records: &str) -> BTreeMap<String, BTreeSet<String>> {
    let records: serde_json::Value = serde_json::from_str(records).unwrap_or_default();
    let all = records["advancements"].as_object().into_iter().flatten();
    let all = all.filter_map(|(id, criteria)| {
        let criteria = criteria.as_object()?.keys().cloned().collect();
        Some((id.clone(), criteria))
    });
    all.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_advancement_is_done_with_one_of_each_list() {
        let list =
            |names: &[&str]| -> Vec<_> { names.iter().map(|one| (*one).to_owned()).collect() };
        let one = Advancement {
            id: String::new(),
            is_shown: false,
            title: None,
            text: None,
            criteria: list(&["cow", "pig", "bee"]),
            needs: vec![list(&["cow", "pig"]), list(&["bee"])],
        };
        let has = |names: &[&str]| one.is_done(&list(names).into_iter().collect());
        assert!(has(&["pig", "bee"]));
        assert!(!has(&["cow", "pig"]) && !has(&[]));
    }

    #[test]
    fn a_key_is_no_title() {
        let key = r#"{"translate": "advancements.story.root.title"}"#;
        assert_eq!(written(key, key), None);
        let text = written("\"Shop\"", r#"{"text": "Buy one"}"#);
        assert_eq!(text.as_deref(), Some("Shop: Buy one"));
    }

    #[test]
    fn the_criteria_of_a_player_are_read() {
        let records = r#"{"stats": {}, "advancements": {"minecraft:story/root": {"table": 17}}}"#;
        let read = read(records);
        assert!(read["minecraft:story/root"].contains("table"));
        assert!(super::read("").is_empty());
    }
}
