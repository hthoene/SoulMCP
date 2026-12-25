//! Things of the game by the names agents give them: `minecraft:oak_sign`, `oak sign`, `#signs`.

use soulkit_server::sdk::{registry_entries, tag_entries};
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
    let mut all = registry_entries(registry).map_err(failed)?;
    all.retain(|id| match distance(id, &words) {
        Some(0) => true,
        Some(_) => fit == Fit::Words,
        None => false,
    });
    all.sort();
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
    if let Some(one) = fitting(registry, name, Fit::Name)?.into_iter().next() {
        return Ok(one);
    }
    let similar = fitting(registry, name, Fit::Words)?;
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
}
