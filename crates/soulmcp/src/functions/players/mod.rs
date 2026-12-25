//! Who plays, and who may.

mod access;
mod ban;
mod bans;
mod find;
mod get;
mod kick;
mod list;
mod message;
mod teleport;
mod unban;
mod whitelist;
mod who;

use soulmcp_core::gate::Kept;
use soulmcp_core::players::Ban;
use soulmcp_core::told::Stop;

use super::Entry;

pub use teleport::go;
pub use who::{Known, in_game, listed, names};

pub const GROUP: &[Entry] = &[
    Entry::of::<ban::BanThem>(),
    Entry::of::<bans::Bans>(),
    Entry::of::<find::Find>(),
    Entry::of::<get::Get>(),
    Entry::of::<kick::Kick>(),
    Entry::of::<list::List>(),
    Entry::of::<message::Message>(),
    Entry::of::<teleport::Teleport>(),
    Entry::of::<unban::Unban>(),
    Entry::of::<whitelist::Whitelist>(),
];

/// The end of something done one player after the other, with its number for undo.run. If it broke
/// off, what was done before stays, can be taken back, and is told.
fn part(
    done: Result<(), Stop>,
    has_begun: bool,
    kept: Kept<'_>,
    names: &[String],
) -> Result<u64, Stop> {
    match done {
        Ok(()) => Ok(kept.has_happened()),
        Err(why) if !has_begun => Err(why),
        Err(why) => {
            let number = kept.has_happened();
            let (Stop::Refused(why) | Stop::Failed(why) | Stop::Unclear(why) | Stop::Ask(why)) =
                why;
            Err(Stop::Failed(format!(
                "It broke off. It is done for {}, which undo.run {number} takes back. {why}",
                listed(names)
            )))
        }
    }
}

/// Bans again whoever was let in, for the reason from before. Nobody is banned twice.
pub fn ban_again(bans: &[Ban]) -> Result<(), Stop> {
    use soulkit_server::sdk::Uuid;
    use soulmcp_core::players::Banned;

    let now = access::bans()?;
    for ban in bans {
        let is_there = now.iter().any(|one| match (&one.who, &ban.who) {
            (Banned::Player { id, .. }, Banned::Player { id: other, .. }) => id == other,
            (one, other) => one == other,
        });
        if is_there {
            continue;
        }
        let reason = ban.reason.as_deref().unwrap_or_default();
        match &ban.who {
            Banned::Player { id, name } => {
                let (id, name) = (Uuid::from_u128(*id), name.clone());
                access::ban(&Known { id, name }, reason)?;
            }
            Banned::Address(address) => access::ban_address(address, reason)?,
        }
    }
    Ok(())
}
