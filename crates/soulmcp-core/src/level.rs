//! Levels: sets of rights a key starts with.

use std::collections::BTreeMap;

use soulkit::config::Named;
use soulkit::message::Text;

use crate::node::{Entry, above};
use crate::settings::LevelSettings;

/// The levels there always are, each with the one it builds on and what it adds.
const BUILT_IN: [(&str, Option<&str>, &[&str]); 6] = [
    // What concerns only the key itself: without it nobody could fetch what a person has agreed to.
    (
        "none",
        None,
        &["events.wait", "me", "jobs.cancel", "jobs.list", "jobs.wait"],
    ),
    (
        "look",
        None,
        &[
            "soulmcp.world.*",
            "advancements.list",
            "bossbars.list",
            "datapacks.list",
            "entities.get",
            "entities.list",
            "events.wait",
            "game.lookup",
            "jobs.cancel",
            "jobs.list",
            "jobs.wait",
            "log.read",
            "me",
            "players.bans",
            "players.find",
            "players.get",
            "players.list",
            "plugins.list",
            "scoreboard.read",
            "server.crowded",
            "server.lag",
            "server.status",
            "soulguard.flags",
            "soulguard.may",
            "soulguard.place",
            "soulplots.areas",
            "soulplots.flags",
            "soulplots.plot",
            "soulplots.plots",
            "world.block",
            "world.blocks",
            "world.heights",
            "world.map",
            "world.search",
            "world.view",
            "worlds.find",
            "worlds.get",
            "worlds.list",
        ],
    ),
    (
        "moderate",
        Some("look"),
        &[
            "advancements.grant",
            "chat.read",
            "chat.say",
            "players.ban",
            "players.kick",
            "players.message",
            "players.teleport",
            "players.unban",
            "players.whitelist",
            "undo.list",
            "undo.run",
        ],
    ),
    (
        "build",
        Some("look"),
        &[
            "entities.change",
            "entities.remove",
            "entities.spawn",
            "souledit.*",
            "undo.list",
            "undo.run",
            "world.put-block",
            "worlds.set",
        ],
    ),
    (
        "operate",
        Some("moderate"),
        &[
            "backups.create",
            "bossbars.set",
            "command.help",
            "command.run",
            "config.read",
            "config.set",
            "entities.change",
            "entities.remove",
            "entities.spawn",
            "pages.*",
            "plugins.disable",
            "plugins.enable",
            "scoreboard.change",
            "soulmcp.page.change.*",
            "soulmcp.page.read.*",
            "server.restart",
            "server.set",
            "souledit.*",
            "soulplots.*",
            "world.put-block",
            "worlds.delete",
            "worlds.load",
            "worlds.set",
        ],
    ),
    (
        "full",
        None,
        &[
            "*",
            "soulmcp.command.*",
            "soulmcp.files.*",
            "soulmcp.page.*",
            "soulmcp.world.*",
        ],
    ),
];

/// The level that may do everything, for which only the console makes keys.
pub const FULL: &str = "full";

/// All levels with their rights, those of the settings included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Levels(BTreeMap<String, Vec<Entry>>);

impl Levels {
    /// The levels there always are and those an admin has added. What is wrong with one is
    /// answered with its name; such a level allows nothing.
    pub fn new(own: &Named<LevelSettings>) -> (Self, Vec<(String, Text)>) {
        let mut levels = BTreeMap::new();
        for (name, base, rights) in BUILT_IN {
            let mut entries: Vec<Entry> = base
                .and_then(|base| levels.get(base).cloned())
                .unwrap_or_default();
            entries.extend(rights.iter().filter_map(|right| Entry::parse(right).ok()));
            levels.insert(name.to_owned(), entries);
        }
        let (mut wrong, built_in) = (Vec::new(), levels.clone());
        for (name, _) in own.iter() {
            let entries = if built_in.contains_key(name) {
                let args = vec![name.to_owned()];
                Err(Text {
                    key: "level.built-in",
                    args,
                })
            } else {
                entries(name, own, &built_in)
            };
            match entries {
                Ok(entries) => {
                    levels.insert(name.to_owned(), entries);
                }
                Err(what) => wrong.push((name.to_owned(), what)),
            }
        }
        (Self(levels), wrong)
    }

    /// The rights of a level; `None` if there is no such level.
    pub fn get(&self, name: &str) -> Option<&[Entry]> {
        self.0.get(name).map(Vec::as_slice)
    }

    /// Their names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

/// The rights of a level of the settings with those it builds on.
fn entries(
    name: &str,
    own: &Named<LevelSettings>,
    built_in: &BTreeMap<String, Vec<Entry>>,
) -> Result<Vec<Entry>, Text> {
    let (mut entries, mut seen, mut at) = (Vec::new(), Vec::new(), name);
    loop {
        if let Some(rights) = built_in.get(at) {
            return Ok(above(&entries, rights));
        }
        let level = own.get(at).filter(|_| !seen.contains(&at));
        let level = level.ok_or_else(|| Text {
            key: "level.unknown",
            args: vec![at.to_owned()],
        })?;
        let rights = level.rights.iter().map(|right| Entry::parse(right));
        entries = above(&entries, &rights.collect::<Result<Vec<_>, _>>()?);
        seen.push(at);
        at = &level.based_on;
    }
}

#[cfg(test)]
mod tests {
    use soulkit::config::Section;

    use super::*;
    use crate::node::Rules;
    use crate::settings::Settings;

    #[test]
    fn plots_are_seen_by_all_and_changed_by_few() {
        let (levels, _) = Levels::new(&Settings::parse("", "").0.levels);
        let may = |level: &str, name: &str| {
            let rules = Rules::new(levels.get(level).unwrap().iter().cloned());
            rules.allow(&format!("soulmcp.fn.{name}"))
        };
        let all = ["none", "look", "moderate", "build", "operate", "full"];
        let sees = [false, true, true, true, true, true];
        assert_eq!(all.map(|level| may(level, "soulplots.plot")), sees);
        assert_eq!(all.map(|level| may(level, "soulguard.may")), sees);
        let changes = [false, false, false, false, true, true];
        assert_eq!(all.map(|level| may(level, "soulplots.clear")), changes);
    }

    #[test]
    fn levels_of_the_settings_build_on_others() {
        let text = "[levels.guard]\nbased-on = 'look'\nrights = ['shop.*', '-world.map']\n\
            [levels.chief]\nbased-on = 'guard'\nrights = ['world.map2']\n\
            [levels.a]\nbased-on = 'b'\n[levels.b]\nbased-on = 'a'\n\
            [levels.full]\nbased-on = 'none'\n[levels.odd]\nrights = ['a b']";
        let (settings, problems) = Settings::parse("", text);
        assert_eq!(problems, []);
        let (levels, wrong) = Levels::new(&settings.levels);
        let wrong: Vec<_> = wrong
            .iter()
            .map(|(name, what)| (name.as_str(), what.key))
            .collect();
        assert_eq!(
            wrong,
            [
                ("a", "level.unknown"),
                ("b", "level.unknown"),
                ("full", "level.built-in"),
                ("odd", "right.wrong"),
            ]
        );
        let chief = Rules::new(levels.get("chief").unwrap().iter().cloned());
        let may = |name: &str| chief.allow(&format!("soulmcp.fn.{name}"));
        let names = ["me", "shop.price", "world.map", "world.map2", "shop"];
        assert_eq!(names.map(may), [true, true, false, true, false]);
        assert!(levels.get("a").is_none());
        assert!(Rules::new(levels.get("full").unwrap().iter().cloned()).allow("soulmcp.fn.x"));
    }
}
