//! The way back through another call: `worlds.set` with the values from before, `players.unban`.

use serde_json::{Value, json};
use soulkit_api::Fields;
use soulkit_api::tools::json as data;
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::Way;

pub const WAY: Way = Way {
    kind: "call",
    check,
    back,
};

/// Taken back by calling a function of ours with this input.
pub fn again(function: &str, input: impl Fields) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({ "function": function, "input": data::from_data(input.into_data()) }),
    }
}

/// Lets `run` have the call that takes it back.
fn with<'a, T>(
    call: &'a Call<'a>,
    data: &Value,
    run: impl FnOnce(&Call<'_>) -> Result<T, Stop>,
) -> Result<T, Stop> {
    let gone = || Stop::refused("The function that could take it back is gone.");
    let name = data["function"].as_str().unwrap_or_default();
    let register = call.register();
    let function = register.find(name).ok_or_else(gone)?;
    let input = data::to_data(data["input"].clone());
    let input = input.map_err(|wrong| Stop::Failed(wrong.to_string()))?;
    run(&call.of(function, input))
}

fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    with(call, data, super::super::check)
}

fn back(call: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    with(call, data, super::super::run).map(|_| None)
}
