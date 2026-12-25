//! What a person reads before something on a page changes.

use std::fmt::Write as _;

use soulkit_api::sdk::calls::Data;

use super::plan::{Line, Plan, short};
use crate::told::Question;

/// Values that are named in a question. The others are in its details.
const MOST_LINES: usize = 8;
/// Letters of a word that may stand among ours.
const MOST_LETTERS: usize = 60;

/// Whether something can stand among our own words without being taken for them: a number, `true`, an
/// id. Never a sentence.
fn is_word(value: &Data) -> bool {
    let is_letter = |c: char| c.is_ascii_alphanumeric() || "._-:/#+".contains(c);
    match value {
        Data::Null | Data::Bool(_) | Data::Int(_) | Data::Float(_) => true,
        Data::Text(text) => {
            !text.is_empty() && text.len() <= MOST_LETTERS && text.chars().all(is_letter)
        }
        _ => false,
    }
}

/// A path among our words.
fn word(path: &str) -> String {
    if is_word(&path.into()) {
        path.to_owned()
    } else {
        "a value".to_owned()
    }
}

/// `price 3 → 5`, and what of it is told apart.
fn told(line: &Line, by_plugin: &mut Vec<String>, by_agent: &mut Vec<String>) -> String {
    let Some(path) = &line.path else {
        return match line.what {
            "make" => "a new one".to_owned(),
            _ => "it is removed".to_owned(),
        };
    };
    let own = |value: &Option<Data>, apart: &mut Vec<String>, name: &str| match value {
        None => "nothing".to_owned(),
        Some(value) if is_word(value) => short(value).trim_matches('"').to_owned(),
        Some(value) => {
            apart.push(format!("{path}: {}", short(value)));
            format!("({name}, see below)")
        }
    };
    let name = word(path);
    match line.what {
        "add" => format!("{name} gets {}", own(&line.new, by_agent, "new entries")),
        "take" => format!("{name} loses {}", own(&line.new, by_agent, "entries")),
        _ => {
            let old = own(&line.old, by_plugin, "a text");
            let new = own(&line.new, by_agent, "a text");
            format!("{name} {old} → {new}")
        }
    }
}

/// What changes, in one sentence for people, and what of it a plugin or the agent has written.
pub fn sentence(plugin: &str, plan: &Plan) -> (String, Vec<String>, Vec<String>) {
    let (mut by_plugin, mut by_agent) = (Vec::new(), Vec::new());
    let mut text = format!("Change the plugin {plugin}");
    let mut place = None;
    for line in plan.lines.iter().take(MOST_LINES) {
        let told = told(line, &mut by_plugin, &mut by_agent);
        if place == Some(&line.place) {
            text.push_str(", ");
        } else {
            text.push_str(if place.is_some() { "; on " } else { ", on " });
            // The name of an object stands in quotation marks, and has none itself.
            text.push_str(&line.place.replace("\\\"", "'"));
            text.push_str(": ");
            place = Some(&line.place);
        }
        text.push_str(&told);
    }
    let more = plan.lines.len().saturating_sub(MOST_LINES);
    if more > 0 {
        let _ = write!(text, "; and {more} more");
    }
    text.push('.');
    (text, by_plugin, by_agent)
}

/// The whole question. `dangers` is what the plugin itself wants to be asked about.
pub fn question(plugin: &str, plan: &Plan, danger: Option<&str>) -> Question {
    let (mut text, by_plugin, by_agent) = sentence(plugin, plan);
    if !plan.power.is_empty() {
        let names: Vec<_> = plan.power.iter().map(|path| word(path)).collect();
        let _ = write!(
            text,
            " By its plugin this can give power over the server: {}.",
            names.join(", ")
        );
    }
    for ask in &plan.asks {
        text.push(' ');
        text.push_str(ask);
    }
    if !plan.lost.is_empty() {
        let _ = write!(text, " Cannot be taken back: {}.", plan.lost.join(", "));
    }
    let said = danger.map(str::to_owned).into_iter();
    let said = said.chain(plan.by_plugin.iter().cloned());
    let old = by_plugin.into_iter().map(|old| format!("until now {old}"));
    let said: Vec<_> = said.chain(old).collect();
    let mut question = Question::from(text)
        .with_words_of_plugin(&super::without(&said.join(" "), &plan.secrets))
        .with_words(&by_agent.join(" "))
        .with_facts(plan.facts.iter().cloned());
    if let Some(danger) = danger {
        question = question.with_facts([format!("the plugin asks: {danger}")]);
    }
    question
}
