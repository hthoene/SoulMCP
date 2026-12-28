//! Which commands of the server a key may run as itself, and what it may do while one runs.
//!
//! A command is allowed by its name, `soulmcp.command.<name>`, or with all others by a group such as
//! `soulmcp.command.*`. A group counts only while `commands.free` is on, and so does a command that
//! runs others: what those do, its name does not tell.

use crate::rights::Rights;
use crate::settings::Commands as Settings;

/// What the right to run a command begins with.
pub const COMMAND: &str = "soulmcp.command.";
/// What the right to hold a permission node of a plugin begins with, for the time a command runs.
pub const PERMISSION: &str = "soulmcp.permission.";
/// For plugins in Java: makes them take an agent for an operator, whom many let do everything. So no
/// group gives it.
pub const OPERATOR: &str = "openbukkit.operator";

/// The nodes of the commands of the game, each with the name of the command behind it.
const GAME: &str = "minecraft.command.";
/// The nodes of what Soulshale's own command can do.
const SERVER: &str = "soulshale.command.";
/// The nodes that let a program use a command of a plugin at all.
const PROGRAM: &str = "soulshale.program.";
/// The owner of the commands of all plugins in Java.
const JAVA: &str = "openbukkit";

/// Commands of the game whose words are only text.
const TALK: [&str; 5] = ["me", "msg", "say", "teammsg", "tell"];

/// A command of the server by its first word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// The word: `tp`, `minecraft:tp`.
    pub name: String,
    /// The permission node that decides who may use it.
    pub node: Option<String>,
    /// The plugin that has added it.
    pub owner: Option<String>,
}

/// How a key may run a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum May {
    /// Not at all.
    No,
    /// Only while `commands.free` is on, which it is not.
    NotNow,
    /// Because it may run exactly this one.
    ByName,
    /// Because it may run any.
    Free,
}

/// What the server can do at a word, and all words for the same.
#[derive(Clone, Debug, Default)]
pub struct Commands(Vec<Command>);

/// A word as rights have it: `//set` of a plugin is `set` there.
fn word(name: &str) -> String {
    name.trim_start_matches('/').to_lowercase()
}

impl Commands {
    /// All commands of the server.
    pub const fn new(all: Vec<Command>) -> Self {
        Self(all)
    }

    /// The commands.
    pub fn iter(&self) -> impl Iterator<Item = &Command> {
        self.0.iter()
    }

    /// The command of a line without its slash.
    pub fn of_line(&self, line: &str) -> Option<&Command> {
        let first = line.split_whitespace().next()?;
        self.0.iter().find(|command| command.name == first)
    }

    /// The name it goes by: that of the command an alias stands for, as far as the server tells.
    pub fn own_name(command: &Command) -> String {
        let of_game = command.node.as_deref();
        let of_game = of_game.and_then(|node| node.strip_prefix(GAME));
        let name =
            of_game.unwrap_or_else(|| match (&command.owner, command.name.split_once(':')) {
                (None, Some(("soulshale" | "minecraft", name))) => name,
                _ => &command.name,
            });
        match (&command.owner, name) {
            (None, "soul") => "soulshale".to_owned(),
            _ => word(name),
        }
    }

    /// All names of the same command. Java plugins do not tell which of theirs are the same.
    fn names(&self, command: &Command) -> Vec<String> {
        let own = Self::own_name(command);
        let mut names = vec![word(&command.name), own.clone()];
        let same = |other: &&Command| match &command.owner {
            None => other.owner.is_none() && Self::own_name(other) == own,
            Some(owner) if owner == JAVA => false,
            // Where another plugin has the name already, it is `<plugin>:<name>`.
            Some(owner) => {
                let bare = |one: &Command| {
                    let rest = one.name.strip_prefix(owner.as_str());
                    let rest = rest.and_then(|rest| rest.strip_prefix(':'));
                    rest.unwrap_or(&one.name).to_owned()
                };
                other.owner.as_ref() == Some(owner) && bare(other) == bare(command)
            }
        };
        names.extend(self.0.iter().filter(same).map(|other| word(&other.name)));
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Whether it stands in a list of the settings, by one of its names, with or without the plugin
    /// in front.
    fn is_among(&self, command: &Command, list: &[String]) -> bool {
        let names = self.names(command);
        let bare = |name: &str| word(name.rsplit(':').next().unwrap_or(name));
        list.iter().any(|one| {
            names
                .iter()
                .any(|name| *name == word(one) || bare(name) == word(one))
        })
    }

    /// Whether a line runs other commands, whatever its own name: by what it is, or since it puts
    /// one somewhere from where it runs later, into a command block or behind a click.
    pub fn runs_others(&self, command: &Command, line: &str, settings: &Settings) -> bool {
        self.is_nested(command, settings) || self.puts_one(command, line)
    }

    /// Whether a command runs others by what it is.
    pub fn is_nested(&self, command: &Command, settings: &Settings) -> bool {
        self.is_among(command, &settings.nested)
    }

    /// Whether a line can put a command somewhere from where it runs later.
    pub fn puts_one(&self, command: &Command, line: &str) -> bool {
        let is_talk = command.owner.is_none() && TALK.contains(&&*Self::own_name(command));
        // Texts of the game can write any letter as an escape, so one of those may be hiding it.
        !is_talk && (line.contains('\\') || line.to_lowercase().contains("command"))
    }

    /// Whether a line does something about which a person is always asked: `whitelist off` counts for
    /// that and all that goes on this way, `op` for all lines of it.
    pub fn always_asks(&self, command: &Command, line: &str, asks: &[String]) -> bool {
        let given: Vec<_> = line.split_whitespace().skip(1).map(word).collect();
        asks.iter().any(|ask| {
            let mut words = ask.split_whitespace();
            let first = words.next().unwrap_or_default().to_owned();
            let rest: Vec<_> = words.map(word).collect();
            !first.is_empty() && self.is_among(command, &[first]) && given.starts_with(&rest)
        })
    }

    /// Whether a key may run a line of a command.
    pub fn may(&self, rights: &Rights, command: &Command, line: &str, settings: &Settings) -> May {
        let may = self.named(rights, command);
        let is_free = settings.free;
        match may {
            May::Free if !is_free => May::NotNow,
            May::ByName if !is_free && self.runs_others(command, line, settings) => May::NotNow,
            may => may,
        }
    }

    /// The same without the settings.
    fn named(&self, rights: &Rights, command: &Command) -> May {
        let names = self.names(command);
        let decided = |name: &str| rights.decide(&format!("{COMMAND}{name}"));
        // `essentials:heal` is `heal` for whoever wants to have it closed, but a right for one of
        // them opens no other.
        let bare = names.iter().filter_map(|name| name.split_once(':'));
        let bare = bare.filter_map(|(_, name)| decided(name));
        let mut all = names
            .iter()
            .filter_map(|name| decided(name))
            .chain(bare.filter(|entry| !entry.allows()));
        let (mut by_name, mut by_group, mut is_closed) = (false, false, false);
        for entry in &mut all {
            match (entry.is_group(), entry.allows()) {
                (false, false) => return May::No,
                (false, true) => by_name = true,
                (true, true) => by_group = true,
                (true, false) => is_closed = true,
            }
        }
        match (by_name, by_group && !is_closed) {
            (true, _) => May::ByName,
            (false, true) => May::Free,
            _ => May::No,
        }
    }

    /// What the server is told about a permission node while a command runs, which it asks for the
    /// command itself, for each that it runs and for whatever a plugin wants to know. `None` leaves
    /// it to what everybody has.
    pub fn holds(
        &self,
        rights: &Rights,
        running: &Command,
        node: &str,
        settings: &Settings,
    ) -> Option<bool> {
        let may = |command: &Command| {
            let may = self.may(rights, command, "", settings);
            matches!(may, May::ByName | May::Free)
        };
        if node == OPERATOR {
            let entry = rights.decide(&format!("{PERMISSION}{OPERATOR}"));
            return Some(entry.is_some_and(|entry| entry.allows() && !entry.is_group()));
        }
        // What a plugin calls its own node says nothing about those of the server.
        let is_of_server = [GAME, SERVER, PROGRAM]
            .iter()
            .any(|start| node.starts_with(start));
        if !is_of_server {
            if let Some(entry) = rights.decide(&format!("{PERMISSION}{node}")) {
                return Some(entry.allows());
            }
            let is_its_own = running.node.as_deref() == Some(node);
            return is_its_own.then(|| may(running));
        }
        let known = |command: &&Command| command.node.as_deref() == Some(node);
        if let Some(command) = self.0.iter().find(known) {
            return Some(may(command));
        }
        if let Some(name) = node.strip_prefix(PROGRAM) {
            return Some(self.0.iter().find(|one| one.name == name).is_some_and(may));
        }
        // What Soulshale's own command can do belongs to it as a whole.
        let name = node.strip_prefix(GAME).unwrap_or("soulshale").to_owned();
        Some(may(&Command {
            name,
            ..Command::default()
        }))
    }
}

impl Rights {
    /// Whether there is any command it may run.
    pub fn runs_commands(&self, is_free: bool) -> bool {
        self.entries().any(|entry| {
            let is_command = entry.whole().starts_with(COMMAND);
            is_command && entry.allows() && (is_free || !entry.is_group())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, node: &str, owner: &str) -> Command {
        let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
        Command {
            name: name.to_owned(),
            node: some(node),
            owner: some(owner),
        }
    }

    fn server() -> Commands {
        let game = |name: &str, of: &str| command(name, &format!("{GAME}{of}"), "");
        Commands::new(vec![
            game("ban", "ban"),
            game("minecraft:ban", "ban"),
            game("tp", "teleport"),
            game("teleport", "teleport"),
            game("execute", "execute"),
            game("setblock", "setblock"),
            game("say", "say"),
            game("whitelist", "whitelist"),
            command("soul", "", ""),
            command("soulshale:soulshale", "", ""),
            command("tps", "soulshale.command.tps", ""),
            command("heal", "", JAVA),
            command("essentials:heal", "essentials.heal", JAVA),
            command("shop:tp", "", "shop"),
            command("buy", "shop.buy", "shop"),
        ])
    }

    fn rights(entries: &[&str]) -> Rights {
        Rights::with(entries)
    }

    #[test]
    fn a_name_counts_for_all_names_of_the_command() {
        use May::{ByName, Free, No, NotNow};
        let (all, closed) = ("soulmcp.command.*", Settings::default());
        let open = Settings {
            free: true,
            ..Settings::default()
        };
        // Rights, a command, and how it may run without and with free commands.
        let cases: &[(&[&str], &str, May, May)] = &[
            (&[], "ban", No, No),
            (&["*"], "ban", No, No),
            (&["soulmcp.command.ban"], "minecraft:ban", ByName, ByName),
            (&["soulmcp.command.tp"], "teleport", ByName, ByName),
            // That of a plugin is another one.
            (&["soulmcp.command.tp"], "shop:tp", No, No),
            (&["soulmcp.command.heal"], "essentials:heal", No, No),
            (&["soulmcp.command.soulshale"], "soul", ByName, ByName),
            (&["soulmcp.command.execute"], "execute", NotNow, ByName),
            // What it puts there runs later.
            (
                &["soulmcp.command.setblock"],
                "setblock 1 2 3 Command_Block{auto:1b}",
                NotNow,
                ByName,
            ),
            (
                &["soulmcp.command.setblock"],
                r#"setblock 1 2 3 x{"\u0043md":1}"#,
                NotNow,
                ByName,
            ),
            (
                &["soulmcp.command.setblock"],
                "setblock 1 2 3 stone",
                ByName,
                ByName,
            ),
            (&["soulmcp.command.say"], "say no command", ByName, ByName),
            (&[all], "ban", NotNow, Free),
            (&[all, "-soulmcp.command.teleport"], "tp", No, No),
            (&[all, "-soulmcp.command.tp"], "teleport", No, No),
            (&[all, "-soulmcp.command.heal"], "essentials:heal", No, No),
            (
                &[all, "-soulmcp.command.essentials:*"],
                "essentials:heal",
                No,
                No,
            ),
            (
                &["-soulmcp.command.*", "soulmcp.command.tp"],
                "tp",
                ByName,
                ByName,
            ),
        ];
        let server = server();
        for (entries, line, without, with) in cases {
            let (rights, command) = (rights(entries), server.of_line(line).unwrap());
            let may = |settings| server.may(&rights, command, line, settings);
            assert_eq!(
                (may(&closed), may(&open)),
                (*without, *with),
                "{entries:?} {line}"
            );
        }
    }

    #[test]
    fn a_command_opens_nothing_but_itself() {
        let (server, closed) = (server(), Settings::default());
        let holds = |entries: &[&str], line: &str, node: &str, settings| {
            server.holds(
                &rights(entries),
                server.of_line(line).unwrap(),
                node,
                settings,
            )
        };
        let ban = &["soulmcp.command.ban", "soulmcp.command.buy"][..];
        for (node, answer) in [
            ("minecraft.command.ban", Some(true)),
            ("minecraft.command.teleport", Some(false)),
            ("minecraft.command.selector", Some(false)),
            ("soulshale.command.restart", Some(false)),
            ("soulshale.program.buy", Some(true)),
            ("soulshale.program.heal", Some(false)),
            ("soulshale.program.nothing", Some(false)),
            ("openbukkit.operator", Some(false)),
            ("shop.buy", None),
        ] {
            assert_eq!(holds(ban, "ban", node, &closed), answer, "{node}");
        }
        assert_eq!(holds(ban, "buy", "shop.buy", &closed), Some(true));
        let more = &[
            "soulmcp.command.buy",
            "soulmcp.permission.shop.*",
            "-soulmcp.permission.shop.buy",
        ];
        assert_eq!(holds(more, "buy", "shop.buy", &closed), Some(false));
        assert_eq!(holds(more, "buy", "shop.sell", &closed), Some(true));
        // Free commands open all of the server, but not what makes plugins look away.
        let open = Settings {
            free: true,
            ..Settings::default()
        };
        let free = &[
            "soulmcp.command.*",
            "soulmcp.permission.*",
            "-soulmcp.command.ban",
        ];
        for (node, answer) in [
            ("minecraft.command.teleport", true),
            ("minecraft.command.ban", false),
            ("soulshale.command.restart", true),
            ("soulshale.program.heal", true),
            ("openbukkit.operator", false),
        ] {
            assert_eq!(holds(free, "execute", node, &open), Some(answer), "{node}");
        }
        let operator = &["soulmcp.permission.openbukkit.operator"];
        assert_eq!(holds(operator, "ban", OPERATOR, &closed), Some(true));
    }

    #[test]
    fn some_lines_always_ask() {
        let server = server();
        let asks = ["whitelist off", "ban"].map(str::to_owned);
        for (line, does) in [
            ("minecraft:ban Ann", true),
            ("whitelist  OFF", true),
            ("whitelist on", false),
            ("tp Ann ban", false),
        ] {
            let command = server.of_line(line).unwrap();
            assert_eq!(server.always_asks(command, line, &asks), does, "{line}");
        }
    }
}
