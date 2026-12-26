//! The way back of bans that were lifted: everybody is banned again, each as before.

use serde_json::{Value, json};
use soulmcp_core::gate::Call;
use soulmcp_core::players::{Ban, Banned, written};
use soulmcp_core::told::{Question, Stop};
use soulmcp_core::undo::{How, Undo};

use super::super::players::{ban_again, listed, question};
use super::Way;

pub const WAY: Way = Way {
    kind: "bans",
    check,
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
        entry["source"] = json!(ban.by);
        entry["created"] = json!(ban.since.map(written));
        entry["expires"] = json!(ban.until.map(written));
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

/// Who is banned again, and counts as with any other ban.
fn check(call: &Call<'_>, data: &Value) -> Result<Option<Question>, Stop> {
    let bans = read(data);
    let whom = |ban: &Ban| match &ban.who {
        Banned::Player { id, name } => (soulkit::uuid::write(*id), name.clone()),
        Banned::Address(address) => (address.clone(), address.clone()),
    };
    let (ids, names): (Vec<_>, Vec<_>) = bans.iter().map(whom).unzip();
    let text = format!("This bans {}.", listed(&names));
    question(call, ids, text.into())
}

fn back(_: &Call<'_>, _: &Undo, data: &Value) -> Result<Option<String>, Stop> {
    ban_again(&read(data))?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lifted_ban_comes_back_as_it_was() {
        let ban = |who, reason: Option<&str>, since, until| Ban {
            who,
            since,
            by: "Console".to_owned(),
            until,
            reason: reason.map(str::to_owned),
        };
        let (id, name) = (7, "Rex".to_owned());
        let all = [
            ban(
                Banned::Player { id, name },
                Some("Fly \"hack\""),
                Some(1_766_678_467),
                Some(1_798_761_600),
            ),
            ban(Banned::Address("198.51.100.7".to_owned()), None, None, None),
        ];
        assert_eq!(read(&bans(&all).data), all);
    }
}
