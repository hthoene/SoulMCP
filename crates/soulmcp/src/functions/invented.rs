//! Functions that are not there yet, to see how agents choose among very many. They answer what
//! a file says and do nothing. Only with the feature `invented`, which no package has.
//!
//! `SOULMCP_INVENTED` names the file. It is written like what plugins offer to agents, and has for
//! each function besides an `answer`, in which `$field` stands for what it was given, or a `refusal`,
//! and the `plugin` it is said to come from; without one it is one of ours.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value as Json;
use soulkit_api::tools::{MOST_TOOLS, Offered, Tool, json};
use soulkit_api::{Unknown, Value as _};
use soulkit_server::sdk::warn;
use soulmcp_core::gate::Call;
use soulmcp_core::register::Source;
use soulmcp_core::told::{Done, Stop};

static ALL: LazyLock<Invented> = LazyLock::new(|| {
    Invented::read().unwrap_or_else(|why| {
        warn!("no invented functions: {why}");
        Invented::default()
    })
});

#[derive(Default)]
struct Invented {
    /// By plugin; ours have none.
    tools: BTreeMap<Option<String>, Vec<Tool>>,
    answers: BTreeMap<String, Result<Json, String>>,
}

impl Invented {
    fn read() -> Result<Self, String> {
        let file = std::env::var("SOULMCP_INVENTED").map_err(|why| why.to_string())?;
        let text = std::fs::read_to_string(file).map_err(|why| why.to_string())?;
        let all: Json = serde_json::from_str(&text).map_err(|why| why.to_string())?;
        let mut by_plugin: BTreeMap<Option<String>, Vec<Json>> = BTreeMap::new();
        for tool in all["tools"].as_array().into_iter().flatten() {
            let plugin = tool["plugin"].as_str().map(str::to_owned);
            by_plugin.entry(plugin).or_default().push(tool.clone());
        }
        let named = by_plugin
            .iter()
            .flat_map(|(plugin, tools)| tools.iter().map(move |tool| (plugin, tool)));
        let answers = named.map(|(plugin, tool)| {
            let answer = match tool["refusal"].as_str() {
                Some(refusal) => Err(refusal.to_owned()),
                None => Ok(tool["answer"].clone()),
            };
            let name = tool["name"].as_str().unwrap_or_default();
            let name = match plugin {
                Some(plugin) => format!("{plugin}.{name}"),
                None => name.to_owned(),
            };
            (name, answer)
        });
        let answers = answers.collect();
        let mut tools = BTreeMap::new();
        for (plugin, of_plugin) in by_plugin {
            // As many as a plugin may offer at once.
            for some in of_plugin.chunks(MOST_TOOLS) {
                let data = json::to_data(serde_json::json!({ "tools": some }));
                let data = data.map_err(|why| why.to_string())?;
                let offered =
                    Offered::read(&data, Unknown::Skipped).map_err(|why| why.to_string())?;
                for one in offered.left_out {
                    warn!(
                        "the invented function {} is left out: {}",
                        one.name, one.why
                    );
                }
                let known: &mut Vec<_> = tools.entry(plugin.clone()).or_default();
                known.extend(offered.tools);
            }
        }
        Ok(Self { tools, answers })
    }
}

/// Those that are said to be ours.
pub fn tools() -> Vec<Tool> {
    ALL.tools.get(&None).cloned().unwrap_or_default()
}

/// Those of plugins that are not there either.
pub fn sources() -> impl Iterator<Item = Source> {
    let plugins = ALL.tools.iter().filter(|(plugin, _)| plugin.is_some());
    plugins.map(|(plugin, tools)| Source::new(plugin.as_deref(), tools.iter().cloned()))
}

/// What one of them answers; nothing if the function is a real one.
pub fn run(call: &Call<'_>) -> Option<Result<Done, Stop>> {
    let answer = ALL.answers.get(&call.function.name)?;
    let input = json::from_data(call.input.clone());
    let answer = answer.clone().map(|answer| filled(answer, &input).into());
    Some(answer.map_err(Stop::Refused))
}

/// Puts what the function was given into its answer.
fn filled(answer: Json, input: &Json) -> Json {
    match answer {
        Json::String(text) => match text.strip_prefix('$') {
            Some(field) => input[field].clone(),
            None => Json::String(text),
        },
        Json::Array(all) => all.into_iter().map(|one| filled(one, input)).collect(),
        Json::Object(all) => {
            let all = all
                .into_iter()
                .map(|(name, one)| (name, filled(one, input)));
            all.collect()
        }
        other => other,
    }
}
