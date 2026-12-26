//! The commands, all below `/soulmcp`, one file each, and the argument types they share.

pub mod key;
pub mod question;

use soulkit::command::{Caller, Commands, Fault, Group, Kind, Offers, Sender};
use soulkit::message::{Message, Text};
use soulkit::uuid;
use soulkit_server::sdk::server_commands;
use soulmcp_core::core::By;
use soulmcp_core::node::Entry;

use crate::{Command, SoulMcp};

soulkit::area! { Command: allow_plugin, functions, log, reload, start, status, stop, test, trust, undo, version }

/// All commands of the plugin.
pub const ALL: Commands<SoulMcp> = &[COMMANDS, key::COMMANDS, question::COMMANDS];

const SOULMCP: Group<SoulMcp> = Group::new(&["soulmcp"]).alone("status");

/// How a command has come. Taken in the command itself, since it is not known later.
#[derive(Clone, Copy, Debug)]
enum From {
    /// Typed here, by a player or on the console.
    Here,
    /// As the console, but by nobody who types there: over RCON or the control socket, by a scheduled
    /// task, a function or another plugin.
    Afar,
}

impl From {
    fn of(caller: &dyn Caller<SoulMcp>) -> Self {
        // Only what the server says for certain counts as typed.
        if caller.attended() == Some(true) {
            Self::Here
        } else {
            Self::Afar
        }
    }

    /// What the console is called in the log.
    fn console(self) -> String {
        let name = match self {
            Self::Here => "console",
            Self::Afar => "console, not typed there",
        };
        name.to_owned()
    }
}

/// Does something as whoever typed the command: the console may give everything, what
/// nobody has typed there all but what only the console may, a player only what they may do themself.
fn as_sender<T>(caller: &dyn Caller<SoulMcp>, from: From, run: impl FnOnce(By<'_>) -> T) -> T {
    let id = match (caller.sender(), from) {
        (Sender::Console, From::Here) => return run(By::Console),
        (Sender::Console, From::Afar) => return run(By::Remote),
        (Sender::Player(id), _) => uuid::write(id),
        // Not served at all; if they were, they could give nothing.
        _ => String::new(),
    };
    let may = |node: &str| !id.is_empty() && caller.may(node);
    run(By::Player { id: &id, may: &may })
}

fn refused(text: Text) -> soulkit::command::Failure {
    Message::from(text).into()
}

/// The id of a key, typed as its name.
#[derive(Clone, Copy, Debug)]
struct KeyName;

impl Kind<SoulMcp> for KeyName {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulMcp>) -> Result<String, Fault> {
        let keys = caller.own().core.keys();
        let id = keys.find(text).map(str::to_owned);
        id.ok_or_else(|| Fault::all(text, Message::new("key.unknown").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        let keys = caller.own().core.keys();
        keys.iter().for_each(|(_, key)| offers.add(&key.name));
    }

    fn explain(&self) -> Message {
        Message::new("kind.key")
    }
}

/// The name of a level.
#[derive(Clone, Copy, Debug)]
struct LevelName;

impl Kind<SoulMcp> for LevelName {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulMcp>) -> Result<String, Fault> {
        let mut levels = caller.own().core.levels().into_iter();
        let level = levels.find(|level| level == text);
        level.ok_or_else(|| Fault::all(text, Message::new("level.unknown").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        let levels = caller.own().core.levels();
        for level in &levels {
            offers.add(level);
        }
    }

    fn explain(&self) -> Message {
        Message::new("kind.level")
    }
}

/// Rights: `players.list`, `players.*`, `soulmcp.see.private`. Without the sign in front.
#[derive(Clone, Copy, Debug)]
struct Node;

impl Kind<SoulMcp> for Node {
    type Value = Entry;

    fn parse(&self, text: &str, _: &dyn Caller<SoulMcp>) -> Result<Entry, Fault> {
        let entry = Entry::parse(text).ok().filter(Entry::allows);
        entry.ok_or_else(|| Fault::all(text, Message::new("right.wrong").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        let register = caller.own().core.register();
        let mut last = "";
        for function in register.functions() {
            offers.add(&function.name);
            if function.name.contains('.') && function.group() != last {
                last = function.group();
                offers.add(&format!("{last}.*"));
            }
        }
        offers.add("soulmcp.see.private");
        for command in server_commands().unwrap_or_default() {
            offers.add(&format!(
                "soulmcp.command.{}",
                command.name.trim_start_matches('/')
            ));
        }
        for name in caller.own().core.settings.get().files.roots.keys() {
            offers.add(&format!("soulmcp.files.{name}"));
        }
        for world in caller.worlds() {
            offers.add(&format!("soulmcp.world.{}", world.folder));
        }
    }

    fn explain(&self) -> Message {
        Message::new("kind.right")
    }
}

/// The full name of a function.
#[derive(Clone, Copy, Debug)]
struct FunctionName;

impl Kind<SoulMcp> for FunctionName {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulMcp>) -> Result<String, Fault> {
        let register = caller.own().core.register();
        let name = register.find(text).map(|function| function.name.clone());
        name.ok_or_else(|| Fault::all(text, Message::new("function.unknown").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        let register = caller.own().core.register();
        let functions = register.functions().iter();
        functions.for_each(|function| offers.add(&function.name));
    }

    fn explain(&self) -> Message {
        Message::new("kind.function")
    }
}

/// The id of a plugin that offers functions, or did.
#[derive(Clone, Copy, Debug)]
struct PluginId;

impl Kind<SoulMcp> for PluginId {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulMcp>) -> Result<String, Fault> {
        let is_letter =
            |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_');
        if text.is_empty() || !text.chars().all(is_letter) {
            return Err(Fault::all(
                text,
                Message::new("function.no-plugin").arg(text),
            ));
        }
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulMcp>, offers: &mut Offers<'_>) {
        for plugin in caller.own().core.plugins() {
            offers.add(&plugin);
        }
    }

    fn explain(&self) -> Message {
        Message::new("kind.plugin")
    }
}

#[cfg(test)]
mod tests;
