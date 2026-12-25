//! What a value may be, in words for an agent.

use soulkit_api::panel::{Choice, Counts, Kind, LEGACY, MINIMESSAGE, Mark, Shape};

use super::Place;

/// Words of a choice that are told.
const MOST_WORDS: usize = 60;
/// Bounds beyond these are none for whoever reads them.
const FAR: f64 = 9.0e15;

fn bounds(from: Option<String>, to: Option<String>) -> String {
    match (from, to) {
        (Some(from), Some(to)) => format!(" from {from} to {to}"),
        (Some(from), None) => format!(", at least {from}"),
        (None, Some(to)) => format!(", at most {to}"),
        (None, None) => String::new(),
    }
}

fn choice(word: &Choice) -> String {
    let title = word.title.as_ref().filter(|title| **title != word.value);
    title.map_or_else(
        || word.value.clone(),
        |title| format!("{} ({title})", word.value),
    )
}

/// What a value of this shape may be.
#[allow(
    clippy::cast_precision_loss,
    reason = "only whether a bound is so far away that it is none"
)]
pub fn words(shape: &Shape) -> String {
    let Some(shape) = shape.usable() else {
        return "something this version of SoulMCP does not know".to_owned();
    };
    match shape.kind() {
        Kind::YesNo => "true or false".to_owned(),
        Kind::Whole { from, to, .. } => {
            let near = |bound: i64| ((bound as f64).abs() < FAR).then(|| bound.to_string());
            format!("a whole number{}", bounds(near(from), near(to)))
        }
        Kind::Decimal {
            from, to, decimals, ..
        } => {
            let near = |bound: f64| (bound.abs() < FAR).then(|| bound.to_string());
            let digits = decimals.map(|most| format!(", at most {most} digits behind the point"));
            let bounds = bounds(near(from), near(to));
            format!("a number{bounds}{}", digits.unwrap_or_default())
        }
        Kind::Text {
            least,
            most,
            markup,
            ..
        } => {
            let least = (least > 0).then(|| least.to_string());
            let bounds = bounds(least, most.map(|most| most.to_string()));
            let bounds = if bounds.is_empty() {
                bounds
            } else {
                format!("{bounds} letters")
            };
            let markup = match markup.as_deref() {
                None => String::new(),
                Some(MINIMESSAGE) => ". Colours are written as MiniMessage: <gold>Name".to_owned(),
                Some(LEGACY) => ". Colours are written &6Name or &#e6b04aName".to_owned(),
                Some(other) => format!(". Colours are written in the way {other}"),
            };
            format!("a text{bounds}{markup}")
        }
        Kind::Word { words, .. } => {
            let some: Vec<_> = words.iter().take(MOST_WORDS).map(choice).collect();
            let more = words.len() - some.len();
            let more = (more > 0).then(|| format!(" and {more} more"));
            format!("one of: {}{}", some.join(", "), more.unwrap_or_default())
        }
        Kind::List { of, most, .. } => {
            let most = most.map(|most| format!(" of at most {most}"));
            format!("a list{}, each {}", most.unwrap_or_default(), words(&of))
        }
        Kind::Record { fields, .. } => {
            let part = |part: &soulkit_api::panel::Part| {
                let may = if part.optional {
                    " (may be missing)"
                } else {
                    ""
                };
                format!("{}{may}: {}", part.name, words(&part.shape))
            };
            let parts: Vec<_> = fields.iter().map(part).collect();
            format!("fields {{{}}}", parts.join("; "))
        }
        Kind::Map { of, .. } => format!("fields with names of your choice, each {}", words(&of)),
        Kind::Player => {
            let says = |name: &str| {
                shape
                    .fields()
                    .get(name)
                    .is_some_and(|is| *is == true.into())
            };
            let group = if says("groups") { ", or g:group" } else { "" };
            let name = if says("names") { ", or n:Name" } else { "" };
            format!("the UUID of a player{group}{name}")
        }
        Kind::World => "a world".to_owned(),
        Kind::Position => "fields {x, y, z}, and world, yaw, pitch if they matter".to_owned(),
        Kind::Area => "an area as text: cuboid <world> x,y,z x,y,z".to_owned(),
        Kind::Id => match shape.fields().get("registry") {
            Some(soulkit_api::sdk::calls::Data::Text(registry)) => {
                format!("the id of a {registry}, such as minecraft:stone")
            }
            _ => "the id of something in the game, such as minecraft:stone".to_owned(),
        },
        Kind::Color { bold, .. } => {
            let bold = if bold { ", and bold behind it" } else { "" };
            format!("a colour: red or #e6b04a{bold}")
        }
        _ => "a text that only the plugin can check".to_owned(),
    }
}

/// Why a value cannot be changed, whatever the rights are; `None` if it can.
pub fn closed(place: &Place) -> Option<&'static str> {
    let block = &place.block;
    if block.power() == Mark::Locked {
        return Some("it is only changed in the file or in the game");
    }
    if block.shape().is_some_and(|shape| shape.usable().is_none()) {
        return Some("this version of SoulMCP does not know what it may be");
    }
    (!place.is_open).then_some("it needs something this version of SoulMCP does not know")
}

/// When a value counts, if that is not at once.
pub fn later(counts: &Counts) -> Option<&'static str> {
    match counts {
        Counts::Now => None,
        Counts::Reload => Some("after the plugin has read its files again"),
        Counts::Restart => Some("from the next start of the server on"),
        _ => Some("later, and nobody here knows when"),
    }
}
