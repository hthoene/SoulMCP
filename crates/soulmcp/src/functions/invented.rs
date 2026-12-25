//! Functions that are not there yet, to see how agents choose among very many. They answer what
//! a file says and do nothing. Only with the feature `invented`, which no package has.
//!
//! `SOULMCP_INVENTED` names the file. It is written like what plugins offer to agents, and has for
//! each function besides an `answer`, in which `$field` stands for what it was given, or a `refusal`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde_json::Value as Json;
use soulkit_api::tools::{Offered, Tool, json};
use soulkit_api::{Unknown, Value as _};
use soulkit_server::sdk::warn;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Done, Stop};

static ALL: LazyLock<Invented> = LazyLock::new(|| {
    Invented::read().unwrap_or_else(|why| {
        warn!("no invented functions: {why}");
        Invented::default()
    })
});

#[derive(Default)]
struct Invented {
    tools: Vec<Tool>,
    answers: BTreeMap<String, Result<Json, String>>,
}

impl Invented {
    fn read() -> Result<Self, String> {
        let file = std::env::var("SOULMCP_INVENTED").map_err(|why| why.to_string())?;
        let text = std::fs::read_to_string(file).map_err(|why| why.to_string())?;
        let all: Json = serde_json::from_str(&text).map_err(|why| why.to_string())?;
        let tools = all["tools"].as_array().into_iter().flatten();
        let answers = tools.map(|tool| {
            let answer = match tool["refusal"].as_str() {
                Some(refusal) => Err(refusal.to_owned()),
                None => Ok(tool["answer"].clone()),
            };
            (tool["name"].as_str().unwrap_or_default().to_owned(), answer)
        });
        let answers = answers.collect();
        let data = json::to_data(all).map_err(|why| why.to_string())?;
        let offered = Offered::read(&data, Unknown::Skipped).map_err(|why| why.to_string())?;
        for one in offered.left_out {
            warn!(
                "the invented function {} is left out: {}",
                one.name, one.why
            );
        }
        let tools = offered.tools;
        Ok(Self { tools, answers })
    }
}

/// All of them.
pub fn tools() -> Vec<Tool> {
    ALL.tools.clone()
}

/// What one of them answers; nothing if the function is a real one.
pub fn run(call: &Call<'_>) -> Option<Result<Done, Stop>> {
    let answer = ALL.answers.get(&call.function.tool.name)?;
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
