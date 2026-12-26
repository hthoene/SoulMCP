//! Commands of the server and its plugins, run as the agent itself: under the name of its key and
//! with no more rights than that has.

mod help;
pub mod program;
mod run;

use soulkit_server::sdk::server_commands;
use soulkit_server::sdk::slots::Permission;
use soulmcp_core::commands::{COMMAND, Command, Commands, May};
use soulmcp_core::gate::Call;
use soulmcp_core::hide;
use soulmcp_core::told::Stop;

use super::Entry;
use super::tick::failed;

pub const GROUP: &[Entry] = &[Entry::of::<help::Help>(), Entry::of::<run::Run>()];

/// The level at which the server takes a program for an operator who may do everything.
const OWNER: u8 = 4;

/// All commands the server knows now.
pub fn known() -> Result<Commands, Stop> {
    let all = server_commands().map_err(failed)?.into_iter();
    let all = all.map(|one| Command {
        name: one.name,
        node: one.permission.filter(|node| !node.is_empty()),
        owner: one.owner.filter(|owner| !owner.is_empty()),
    });
    Ok(Commands::new(all.collect()))
}

/// The command of a line, if the key may run it, and how.
pub fn allowed(call: &Call<'_>, commands: &Commands, line: &str) -> Result<(Command, May), Stop> {
    let first = line.split_whitespace().next().unwrap_or_default();
    let shown = hide::line(first, 64);
    let command = commands.of_line(line).ok_or_else(|| {
        Stop::Refused(format!(
            "The server has no command {shown}. command.help has those you may run."
        ))
    })?;
    let own = Commands::own_name(command);
    match commands.may(&call.view.rights, command, line, &call.settings().commands) {
        May::No => Err(Stop::Refused(format!(
            "Your key may not run {shown}: it lacks the right {COMMAND}{own}. Only a person can give it."
        ))),
        May::NotNow => Err(Stop::Refused(format!(
            "Your key may not run {shown}: {} That is off here (commands.free in the settings), and only \
             a person can change it.",
            if commands.runs_others(command, line, &call.settings().commands) {
                "it runs other commands or puts one somewhere, so it needs free commands."
            } else {
                "the right for it is one for free commands."
            }
        ))),
        may => Ok((command.clone(), may)),
    }
}

/// Runs a line in a world with what the key may, and nothing else.
fn run_as_key(
    call: &Call<'_>,
    world: soulkit_server::sdk::World,
    commands: Commands,
    (command, may): (Command, May),
    line: &str,
) -> Result<program::Ran, Stop> {
    let level = if may == May::Free { OWNER } else { 0 };
    // Asked on any thread of the server while the line runs: nothing in it is locked.
    let (rights, settings) = (call.view.rights.clone(), call.settings());
    let holds = move |node: &str| {
        let holds = commands.holds(&rights, &command, node, &settings.commands);
        match holds {
            Some(true) => Permission::Allow,
            Some(false) => Permission::Deny,
            None => Permission::Undefined,
        }
    };
    program::run(call, world, line, level, holds)
}
