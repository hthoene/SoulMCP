//! Backups of the worlds.

mod create;
mod list;

use soulkit_server::sdk::backups::{self, Backup};
use soulkit_server::sdk::{Error, ErrorCode};
use soulmcp_core::told::Stop;

use super::Entry;
use super::tick::failed;

pub const GROUP: &[Entry] = &[Entry::of::<create::Create>(), Entry::of::<list::List>()];

/// Every backup there is, the newest first.
fn kept() -> Result<Vec<Backup>, Stop> {
    let is_blocked = |error: &Error| error.code() == ErrorCode::Denied;
    backups::list().map_err(|error| match error {
        error if is_blocked(&error) => Stop::refused(
            "The server does not allow it: commands.blocked in its soulshale.toml has the command \
             for backups.",
        ),
        error => failed(error),
    })
}
