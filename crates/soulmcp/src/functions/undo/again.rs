//! The way back through another call: `worlds.set` with the values from before, `players.unban`.

use serde_json::{Value, json};
use soulkit_api::Fields;
use soulkit_api::tools::json as data;
use soulmcp_core::gate::Call;
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, Undo};

use super::Way;

pub const WAY: Way = Way { kind: "call", back };

/// Taken back by calling a function of ours with this input.
#[allow(dead_code, reason = "for the functions that change something")]
pub fn again(function: &str, input: impl Fields) -> How {
    How {
        kind: WAY.kind.to_owned(),
        data: json!({ "function": function, "input": data::from_data(input.into_data()) }),
    }
}

fn back(call: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    let gone = || Stop::refused("The function that could take it back is gone.");
    let name = data["function"].as_str().unwrap_or_default();
    let register = call.register();
    let function = register.find(name).ok_or_else(gone)?;
    let input = data::to_data(data["input"].clone());
    let input = input.map_err(|wrong| Stop::Failed(wrong.to_string()))?;
    super::super::run(&call.of(function, input)).map(|_| None)
}
