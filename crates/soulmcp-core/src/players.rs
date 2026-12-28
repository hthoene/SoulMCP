//! What the server writes about players, read: bans and statistics.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::time;

/// Somebody who is kept out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ban {
    /// Who it is.
    pub who: Banned,
    /// Since when, in seconds since 1970.
    pub since: Option<u64>,
    /// Who has done it.
    pub by: String,
    /// Until when, in seconds since 1970; `None` for ever.
    pub until: Option<u64>,
    /// Why, if somebody has said so.
    pub reason: Option<String>,
}

/// Who a ban is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Banned {
    /// A player.
    Player {
        /// The id.
        id: u128,
        /// The name when they were banned.
        name: String,
    },
    /// Everybody with this address.
    Address(String),
}

impl Ban {
    /// Reads an entry of `banned-players.json` or `banned-ips.json`.
    pub fn read(entry: &str) -> Option<Self> {
        let entry: Value = serde_json::from_str(entry).ok()?;
        let text = |name: &str| entry[name].as_str().filter(|text| !text.is_empty());
        let who = match text("ip") {
            Some(address) => Banned::Address(address.to_owned()),
            None => Banned::Player {
                id: soulkit::uuid::read(text("uuid")?)?,
                name: text("name").unwrap_or_default().to_owned(),
            },
        };
        Some(Self {
            who,
            since: text("created").and_then(moment),
            by: text("source").unwrap_or_default().to_owned(),
            // The server takes an end it cannot read for none, too.
            until: text("expires").and_then(moment),
            reason: text("reason").map(str::to_owned),
        })
    }
}

/// Writes a time as the server has it in its lists.
pub fn written(seconds: u64) -> String {
    time::text(seconds).replace('T', " ").replace('Z', " +0000")
}

/// Reads `2026-12-25 16:01:07 +0100`.
fn moment(text: &str) -> Option<u64> {
    let mut parts = text.split(' ');
    let (day, clock, zone) = (parts.next()?, parts.next()?, parts.next()?);
    let there = time::parse(&format!("{day}T{clock}Z"))?;
    let (sign, zone) = zone.split_at_checked(1)?;
    let number: u64 = zone.parse().ok().filter(|_| zone.len() == 4)?;
    let ahead = number / 100 * 3600 + number % 100 * 60;
    match sign {
        "+" => there.checked_sub(ahead),
        "-" => there.checked_add(ahead),
        _ => None,
    }
}

/// What a player has done so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    /// Ticks in the game.
    pub played_ticks: u64,
    /// Blocks they have mined.
    pub mined: u64,
    /// The general ones that are not 0, with their units in the names.
    pub general: BTreeMap<String, u64>,
}

impl Statistics {
    /// Reads those of the server: of a player in the game (`minecraft.custom:minecraft.jump`), or a
    /// file of `players/stats` (`minecraft:jump` within `minecraft:custom`).
    pub fn read(json: &str) -> Option<Self> {
        let json: Value = serde_json::from_str(json).ok()?;
        let mut found = Self::default();
        for (name, value) in json.get("stats")?.as_object()? {
            if let Some(group) = value.as_object() {
                for (name_in, value) in group {
                    found.add(name, name_in, value);
                }
            } else if let Some((group, name_in)) = name.split_once(':') {
                found.add(group, name_in, value);
            }
        }
        Some(found)
    }

    fn add(&mut self, group: &str, name: &str, value: &Value) {
        let Some(value) = value.as_u64().filter(|value| *value > 0) else {
            return;
        };
        let last = |name: &str| {
            name.rsplit([':', '.'])
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        match last(group).as_str() {
            "mined" => self.mined = self.mined.saturating_add(value),
            "custom" => {
                let name = last(name).replace('_', "-");
                if name == "play-time" {
                    self.played_ticks = value;
                } else if let Some(way) = name.strip_suffix("-one-cm") {
                    self.general.insert(format!("{way}-blocks"), value / 100);
                } else if name.ends_with("-time") || name.starts_with("time-since") {
                    self.general.insert(format!("{name}-seconds"), value / 20);
                } else {
                    self.general.insert(name, value);
                }
            }
            _ => {}
        }
        self.general.retain(|_, value| *value > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bans_are_read() {
        let entry = r#"{"uuid":"00000000-0000-0000-0000-000000000007","name":"Rex",
            "created":"2026-12-25 16:01:07 +0100","source":"Console","expires":"forever",
            "reason":"Fly hack"}"#;
        let ban = Ban::read(entry).unwrap();
        assert_eq!(ban.since.map(time::text).unwrap(), "2026-12-25T15:01:07Z");
        let name = "Rex".to_owned();
        assert_eq!(ban.who, Banned::Player { id: 7, name });
        assert_eq!((ban.until, ban.reason.unwrap()), (None, "Fly hack".into()));

        let entry = r#"{"ip":"198.51.100.7","expires":"2027-01-01 00:00:00 -0130"}"#;
        let ban = Ban::read(entry).unwrap();
        assert_eq!(ban.who, Banned::Address("198.51.100.7".to_owned()));
        let until = ban.until.unwrap();
        assert_eq!(time::text(until), "2027-01-01T01:30:00Z");
        assert_eq!(moment(&written(until)), Some(until));
        assert_eq!((ban.since, ban.reason), (None, None));

        for wrong in ["", "[]", "{}", r#"{"uuid":"7"}"#] {
            assert_eq!(Ban::read(wrong), None);
        }
        for wrong in [
            "é",
            "a b",
            "2026-12-25 16:01:07 é",
            "2026-12-25 16:01:07 +1",
        ] {
            assert_eq!(moment(wrong), None);
        }
    }

    #[test]
    fn statistics_of_a_file_are_those_of_the_game() {
        let game = r#"{"stats":{"minecraft.custom:minecraft.play_time":72000,
            "minecraft.custom:minecraft.walk_one_cm":1250,"minecraft.custom:minecraft.jump":3,
            "minecraft.custom:minecraft.sneak_time":40,"minecraft.custom:minecraft.fly_one_cm":7,
            "minecraft.mined:minecraft.stone":5,"minecraft.mined:minecraft.dirt":2},
            "advancements":{}}"#;
        let file = r#"{"stats":{"minecraft:custom":{"minecraft:play_time":72000,
            "minecraft:walk_one_cm":1250,"minecraft:jump":3,"minecraft:sneak_time":40,
            "minecraft:fly_one_cm":7},
            "minecraft:mined":{"minecraft:stone":5,"minecraft:dirt":2}},"DataVersion":1}"#;
        let found = Statistics::read(game).unwrap();
        assert_eq!(Statistics::read(file), Some(found.clone()));
        assert_eq!((found.played_ticks, found.mined), (72_000, 7));
        let general = [("jump", 3), ("sneak-time-seconds", 2), ("walk-blocks", 12)];
        let general = general.map(|(name, value)| (name.to_owned(), value));
        assert_eq!(found.general, BTreeMap::from(general));
        assert_eq!(Statistics::read("{}"), None);
    }
}
