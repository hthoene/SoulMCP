use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::slots::Permission;
use soulmcp_core::commands::{Commands, May};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::super::places::find;
use super::super::{Own, Reply};
use super::{allowed, known, program};

/// The command of the server that tells how others are written.
const HELP: &str = "minecraft.command.help";
/// Lines of how one is written.
const MOST_LINES: usize = 100;

record! {
    /// Which commands.
    pub struct Input {
        /// Only how this one is written, such as `time`.
        command: Option<String>,
        /// Only commands with this text in their name.
        text: Option<String>,
        /// How many, up to 500.
        limit: u32 = 100,
    }
}

record! {
    /// A command.
    pub struct Row {
        /// Its name.
        name: String,
        /// The plugin it belongs to, `openbukkit` for all in Java; missing for those of the server.
        plugin: Option<String>,
        /// Whether a person is asked each time.
        asks: bool = false,
    }
}

record! {
    /// What the key may run.
    pub struct Answer {
        /// The commands, by name.
        commands: Vec<Row>,
        /// How many more there are.
        left_out: u32 = 0,
        /// The ways to write the one that was asked for, as far as your key may.
        written: Vec<String> = Vec::new(),
    }
}

pub struct Help;

/// What the server says about how a command is written.
fn written(call: &Call<'_>, commands: Commands, line: &str) -> Result<Vec<String>, Stop> {
    let (command, _) = allowed(call, &commands, line)?;
    let (world, _) = find(call, None)?;
    let (rights, settings) = (call.view.rights.clone(), call.settings());
    let ask = format!("minecraft:help {}", command.name);
    // `help` shows only what whoever asks may use, and changes nothing.
    let holds = move |node: &str| match commands.holds(&rights, &command, node, &settings.commands)
    {
        _ if node == HELP => Permission::Allow,
        Some(true) => Permission::Allow,
        Some(false) => Permission::Deny,
        None => Permission::Undefined,
    };
    let ran = program::run(call, world, &ask, 0, holds)?;
    let lines = call.view.hide().text(&ran.says);
    let lines = lines.lines().filter(|line| !line.trim().is_empty());
    Ok(lines
        .take(MOST_LINES)
        .map(|line| hide::line(line, 500))
        .collect())
}

impl Own for Help {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The commands of the server and its plugins that your key may run with command.run, and \
            how one of them is written.";
        Tool::read("command.help", text).title("Commands you may run")
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (commands, settings) = (known()?, call.settings());
        let wanted = input
            .command
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let wanted = wanted.map(|line| line.strip_prefix('/').unwrap_or(line));
        let text = input.text.as_deref().unwrap_or_default().to_lowercase();
        let rows = commands.iter().filter_map(|command| {
            let may = commands.may(&call.view.rights, command, "", &settings.commands);
            let is_wanted =
                wanted.is_none_or(|line| line.split_whitespace().next() == Some(&command.name));
            let is_free = match may {
                May::Free => true,
                May::ByName => false,
                May::No | May::NotNow => return None,
            };
            // `minecraft:tp` is only another way to write `tp`.
            let is_double = command.owner.is_none() && command.name.contains(':');
            let is_shown = is_wanted && command.name.to_lowercase().contains(&text);
            (is_shown && (!is_double || wanted.is_some())).then(|| Row {
                name: hide::line(&command.name, 100),
                plugin: command.owner.as_deref().map(|owner| hide::line(owner, 64)),
                asks: is_free
                    || commands.runs_others(command, "", &settings.commands)
                    || commands.always_asks(command, &command.name, &settings.confirm.commands),
            })
        });
        let mut rows: Vec<_> = rows.collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        let most = input.limit.clamp(1, 500) as usize;
        let left_out = u32::try_from(rows.len().saturating_sub(most)).unwrap_or(u32::MAX);
        rows.truncate(most);
        let written = match wanted {
            Some(line) => written(call, commands, line)?,
            None => Vec::new(),
        };
        Ok(Answer {
            commands: rows,
            left_out,
            written,
        }
        .into())
    }
}
