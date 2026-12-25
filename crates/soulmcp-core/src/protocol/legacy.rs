//! The protocol before 2026-07-28, which begins with `initialize`. We give out no session, which
//! it allows, so there is none to lose. When nobody speaks it any more, this file goes.

use serde_json::{Map, Value};

use super::{Wish, Wrong, call, client, list, unknown};

/// The versions, the newest one first.
pub const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// Whether it is one of them.
pub(super) fn is_one(version: &str) -> bool {
    VERSIONS.contains(&version)
}

/// The version we go on with when an agent would like this one.
pub fn agreed(version: &str) -> &'static str {
    let known = VERSIONS.iter().find(|known| **known == version);
    known.copied().unwrap_or(VERSIONS[0])
}

pub(super) fn read(
    method: &str,
    params: &Map<String, Value>,
) -> Result<(Option<String>, Wish), Wrong> {
    let mut program = None;
    let wish = match method {
        "initialize" => {
            program = client(params.get("clientInfo"));
            let version = params.get("protocolVersion").and_then(Value::as_str);
            Ok(Wish::Initialize(version.unwrap_or_default().to_owned()))
        }
        "ping" => Ok(Wish::Ping),
        "tools/list" => list(params),
        "tools/call" => call(params),
        other => Err(unknown(other)),
    };
    // What was understood is answered with 200, also an error.
    let wish = wish.map_err(|wrong| Wrong {
        status: 200,
        ..wrong
    })?;
    Ok((program, wish))
}
