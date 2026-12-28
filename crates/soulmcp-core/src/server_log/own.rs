//! What SoulMCP itself has written into the log, for whoever does not see private data.
//!
//! The console shows a person all an agent wants to do before they agree, and what the console shows
//! stands in the log. So of these lines only what is known to be harmless is told; everything else,
//! also a text an admin has changed, is hidden.

use serde_json::{Map, Value};

use crate::hide::HIDDEN;

/// The plugin these lines are of.
pub(super) const PLUGIN: &str = "soulmcp";
/// How harmless lines begin.
const HARMLESS: [&str; 3] = [
    "agents with a key can connect at ",
    "agents can no longer connect: ",
    "the new certificate is in use",
];
/// What is told of a line that `log.also-console` has written.
const TOLD: [&str; 4] = ["what", "key", "function", "job"];

/// A line without what an agent has given to a function. Warnings and errors have nothing of that
/// in them and do not come here.
pub(super) fn without_input(text: &str) -> String {
    let is_whole = !text.contains('\n');
    if is_whole
        && (HARMLESS.iter().any(|start| text.starts_with(start))
            || is_offer(text)
            || is_command(text))
    {
        return text.to_owned();
    }
    question(text)
        .or_else(|| call(text))
        .unwrap_or_else(|| HIDDEN.to_owned())
}

/// Whether it is the name of a key, a plugin or a function.
fn is_name(text: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || "_-.".contains(c);
    !text.is_empty() && text.chars().all(is_part)
}

/// `shop offers functions for agents. They count after /soulmcp allow-plugin shop`
fn is_offer(text: &str) -> bool {
    let parts = text.split_once(" offers functions for agents. They count after ");
    parts.is_some_and(|(plugin, how)| {
        is_name(plugin) && how.strip_prefix("/soulmcp allow-plugin ") == Some(plugin)
    })
}

/// `helper issued server command: /time set day`, which the server writes of an agent as of a player.
/// The words behind it are hidden as those of one.
fn is_command(text: &str) -> bool {
    let parts = text.split_once(" issued server command: /");
    parts.is_some_and(|(key, _)| is_name(key))
}

/// `The agent helper waits for you: Set the balance to 5 (shop.set)`: who asks, and for what.
fn question(text: &str) -> Option<String> {
    const WAITS: &str = " waits for you: ";
    let (key, asked) = text.strip_prefix("The agent ")?.split_once(WAITS)?;
    let (_, function) = asked.strip_suffix(')')?.rsplit_once('(')?;
    (is_name(key) && is_name(function))
        .then(|| format!("The agent {key}{WAITS}{HIDDEN} ({function})"))
}

/// A line of our own log.
fn call(text: &str) -> Option<String> {
    let call: Map<String, Value> = serde_json::from_str(text).ok()?;
    let is_told = |value: &Value| value.is_u64() || value.as_str().is_some_and(is_name);
    let told = TOLD.iter().filter_map(|name| {
        let value = call.get(*name).filter(|value| is_told(value))?;
        Some(format!("{name}: {value}"))
    });
    let mut told: Vec<_> = told.collect();
    told.push(HIDDEN.to_owned());
    Some(told.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_harmless_is_told() {
        for text in [
            "agents with a key can connect at http://127.0.0.1:25590/mcp",
            "shop offers functions for agents. They count after /soulmcp allow-plugin shop",
            "helper issued server command: /time set day",
        ] {
            assert_eq!(without_input(text), text);
        }
        for (text, told) in [
            (
                "The agent a.b waits for you: Set 5 (or 6) waits for you: (7) (shop.set)",
                "The agent a.b waits for you: <hidden> (shop.set)",
            ),
            (
                r#"{"function":"shop.set","input":{"to":5},"job":3,"key":"a","what":"asks","why":"5"}"#,
                r#"what: "asks", key: "a", function: "shop.set", job: 3, <hidden>"#,
            ),
            // What an agent has called a function that is not there.
            (
                r#"{"function":"set 5","what":"refused"}"#,
                r#"what: "refused", <hidden>"#,
            ),
        ] {
            assert_eq!(without_input(text), told);
        }
        for text in [
            "",
            "  with {\"to\":5}",
            "  agents with a key can connect at 5",
            "agents with a key can connect at 5\n5",
            "Der Agent a wartet: Set 5 (shop.set)",
            "The agent a waits for you: Set (5 5)",
            "5 offers functions for agents. They count after 5",
            "{\"to\":5",
        ] {
            assert_eq!(without_input(text), HIDDEN, "{text}");
        }
    }
}
