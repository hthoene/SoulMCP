//! The way back of bans that were lifted: everybody is banned again, each for their own reason.

use serde_json::{Value, json};
use soulmcp_core::gate::Call;
use soulmcp_core::players::{Ban, Banned};
use soulmcp_core::told::Stop;
use soulmcp_core::undo::{How, Undo};

use super::super::players::ban_again;
use super::Way;

pub const WAY: Way = Way {
    kind: "bans",
    check: |_, _| Ok(None),
    back,
};

/// Taken back by banning them again.
pub fn bans(bans: &[Ban]) -> How {
    // As the server writes them, so that they are read like its own.
    let entry = |ban: &Ban| {
        let mut entry = match &ban.who {
            Banned::Player { id, name } => {
                json!({ "uuid": soulkit::uuid::write(*id), "name": name })
            }
            Banned::Address(address) => json!({ "ip": address }),
        };
        entry["reason"] = json!(ban.reason);
        entry
    };
    How {
        kind: WAY.kind.to_owned(),
        data: bans.iter().map(entry).collect(),
    }
}

fn read(data: &Value) -> Vec<Ban> {
    let entries = data.as_array().into_iter().flatten();
    entries
        .filter_map(|entry| Ban::read(&entry.to_string()))
        .collect()
}

fn back(_: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    ban_again(&read(data))?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lifted_ban_comes_back_with_its_reason() {
        let ban = |who, reason: Option<&str>| Ban {
            who,
            since: None,
            by: String::new(),
            until: None,
            reason: reason.map(str::to_owned),
        };
        let (id, name) = (7, "Rex".to_owned());
        let all = [
            ban(Banned::Player { id, name }, Some("Fly \"hack\"")),
            ban(Banned::Address("198.51.100.7".to_owned()), None),
        ];
        assert_eq!(read(&bans(&all).data), all);
    }
}
