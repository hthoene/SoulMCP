//! Things of the game by the names agents give them: `minecraft:oak_sign`, `oak sign`, `#signs`.

use soulkit_server::sdk::{registry_entries, tag_entries, translations};
use soulmcp_core::told::Stop;

use super::tick::failed;

/// The words of a name, however it is written.
pub fn words(name: &str) -> Vec<String> {
    let name = name.trim().to_lowercase();
    let name = name.strip_prefix("minecraft:").unwrap_or(&name);
    let words = name.split([' ', '_', '-']);
    words
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// How far a name is from what was asked for, 0 if it is exactly that; `None` if it does not fit.
pub fn distance(name: &str, words: &[String]) -> Option<usize> {
    let path = name.split_once(':').map_or(name, |(_, path)| path);
    let whole = words.join("_");
    if whole == name || whole == path {
        return Some(0);
    }
    let fits = words.iter().all(|word| name.contains(word.as_str()));
    fits.then_some(name.len())
}

/// What players read for an entry of a registry in English, such as `Block of Quartz` for
/// `minecraft:quartz_block`; `None` for what a data pack or a plugin has added, and for registries
/// whose entries nobody reads.
pub fn english(registry: &str, id: &str) -> Option<String> {
    let kinds: &[&str] = match registry {
        "minecraft:block" => &["block"],
        // One that places a block is called like the block.
        "minecraft:item" => &["item", "block"],
        "minecraft:entity_type" => &["entity"],
        "minecraft:worldgen/biome" => &["biome"],
        "minecraft:enchantment" => &["enchantment"],
        _ => return None,
    };
    let path = id.strip_prefix("minecraft:")?;
    let mut names = kinds.iter().map(|kind| format!("{kind}.minecraft.{path}"));
    names.find_map(|key| translations::vanilla(&key).ok())
}

/// How far an English name is from what was asked for, like [`distance`].
pub fn called(name: &str, asked: &[String]) -> Option<usize> {
    let name = words(name);
    if name == asked {
        return Some(0);
    }
    let has = |word: &String| name.iter().any(|own| own.contains(word.as_str()));
    let length = || name.iter().map(String::len).sum::<usize>();
    (!asked.is_empty() && asked.iter().all(has)).then(|| length().max(1))
}

/// How exactly entries fit a name, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// It is the name of one.
    Name,
    /// It is a tag, which stands for several.
    Tag,
    /// They have all of its words.
    Words,
}

pub const FITS: [Fit; 3] = [Fit::Name, Fit::Tag, Fit::Words];

/// The entries of a registry that fit a name that way; none is no error.
pub fn fitting(registry: &str, name: &str, fit: Fit) -> Result<Vec<String>, Stop> {
    let tag = name.trim().strip_prefix('#');
    let words = words(tag.unwrap_or(name));
    if words.is_empty() || (tag.is_some() && fit != Fit::Tag) {
        return Ok(Vec::new());
    }
    if fit == Fit::Tag {
        // There is none of this name if it fails.
        let name = words.join("_");
        let name = if name.contains(':') {
            name
        } else {
            format!("minecraft:{name}")
        };
        return Ok(tag_entries(registry, &name).unwrap_or_default());
    }
    let fits = |far: Option<usize>| far.is_some_and(|far| far == 0 || fit == Fit::Words);
    let mut all = registry_entries(registry).map_err(failed)?;
    all.sort();
    let by_id = |id: &&String| fits(distance(id, &words));
    let found: Vec<_> = all.iter().filter(by_id).cloned().collect();
    if !found.is_empty() {
        return Ok(found);
    }
    // Only then by what players read: an id says exactly what is meant.
    all.retain(|id| fits(english(registry, id).and_then(|name| called(&name, &words))));
    Ok(all)
}

/// The entries of a registry a name means: that one, those of a tag, or those with its words.
/// `what` they are is for the refusal.
pub fn meant(registry: &str, name: &str, what: &str) -> Result<Vec<String>, Stop> {
    for fit in FITS {
        let found = fitting(registry, name, fit)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Err(Stop::Refused(format!(
        "There is no {what} {name}. game.lookup finds names by a part of them."
    )))
}

/// The one entry of a registry a name means.
pub fn exactly(registry: &str, name: &str, what: &str) -> Result<String, Stop> {
    let mut found = fitting(registry, name, Fit::Name)?;
    let similar = match found.len() {
        0 => fitting(registry, name, Fit::Words)?,
        1 => return Ok(found.remove(0)),
        // Several are called the same in English, such as all music discs. Of the same id in
        // several name spaces it is the first.
        _ if distance(&found[0], &words(name)) == Some(0) => return Ok(found.remove(0)),
        _ => found,
    };
    let similar: Vec<_> = similar
        .iter()
        .take(8)
        .map(|id| super::places::plain(id))
        .collect();
    Err(Stop::Refused(if similar.is_empty() {
        format!("There is no {what} {name}. game.lookup finds names by a part of them.")
    } else {
        format!(
            "There is no {what} {name}. There is: {}.",
            similar.join(", ")
        )
    }))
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

    #[test]
    fn a_name_is_found_as_players_read_it() {
        let quartz = words("block of quartz");
        assert_eq!(called("Block of Quartz", &quartz), Some(0));
        assert_eq!(called("Block of Quartz", &words("Quartz block")), Some(13));
        assert_eq!(called("Quartz Stairs", &quartz), None);
        assert_eq!(called("Jack o'Lantern", &words("lantern")), Some(13));
        assert_eq!(called("Stone", &[]), None);
    }
}
