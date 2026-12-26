//! The lists of the server that say who may join.

use soulkit_server::sdk::abi::server::{AccessEntry, access_list};
use soulkit_server::sdk::abi::{Str, size_of};
use soulkit_server::sdk::{Player, Uuid, raw};
use soulmcp_core::gate::now;
use soulmcp_core::players::{Ban, Banned};
use soulmcp_core::time;
use soulmcp_core::told::Stop;

use super::super::tick::failed;
use super::who::Known;

/// Puts somebody on a list or takes them off.
#[expect(
    unsafe_code,
    reason = "the SDK has no safe call for addresses, for the switch of the whitelist, and for the \
              name of a player who has never been here"
)]
fn set(list: u32, player: Uuid, name: &str, reason: &str, is_on: bool) -> Result<(), Stop> {
    let entry = AccessEntry {
        size: size_of::<AccessEntry>(),
        list,
        player,
        name: Str::new(name),
        reason: Str::new(reason),
        source: Str::EMPTY,
        created: 0,
        expires: 0,
    };
    // SAFETY: the record is as the interface describes it, and what its two texts point to is
    // borrowed until the call has returned. The server copies them.
    unsafe { raw::server::access_set(&entry, is_on) }.map_err(failed)
}

/// Bans a player. The server sends them away.
pub fn ban(who: &Known, reason: &str) -> Result<(), Stop> {
    set(access_list::BAN, who.id, &who.name, reason, true)
}

/// Bans an address. The server sends away whoever has it.
pub fn ban_address(address: &str, reason: &str) -> Result<(), Stop> {
    set(access_list::IP_BAN, Uuid::NIL, address, reason, true)
}

/// Lifts a ban.
pub fn unban(who: &Banned) -> Result<(), Stop> {
    match who {
        Banned::Player { id, name } => set(access_list::BAN, Uuid::from_u128(*id), name, "", false),
        Banned::Address(address) => set(access_list::IP_BAN, Uuid::NIL, address, "", false),
    }
}

/// Everybody who is kept out now, players and then addresses.
pub fn bans() -> Result<Vec<Ban>, Stop> {
    let mut all = Vec::new();
    for list in [access_list::BAN, access_list::IP_BAN] {
        let entries = raw::strings(|out| raw::server::ban_entries(list, out));
        all.extend(
            entries
                .map_err(failed)?
                .iter()
                .filter_map(|one| Ban::read(one)),
        );
    }
    let now = time::text(now());
    // The server forgets one whose time is over when that player comes the next time.
    all.retain(|ban| ban.until.as_ref().is_none_or(|until| *until > now));
    Ok(all)
}

/// Whether only those on the whitelist may join.
pub fn is_whitelist_on() -> Result<bool, Stop> {
    raw::server::access_get(access_list::WHITELIST_ON, Uuid::NIL, "").map_err(failed)
}

/// Switches that.
pub fn switch_whitelist(is_on: bool) -> Result<(), Stop> {
    set(access_list::WHITELIST_ON, Uuid::NIL, "", "", is_on)
}

/// Puts a player on the whitelist, or takes them off.
pub fn whitelist(who: &Known, is_on: bool) -> Result<(), Stop> {
    set(access_list::WHITELIST, who.id, &who.name, "", is_on)
}

/// The ids on the whitelist, whether it is on or not.
pub fn whitelisted() -> Result<Vec<Uuid>, Stop> {
    let ids = raw::values(|out| raw::server::access_list(access_list::WHITELIST, out));
    ids.map_err(failed)
}

/// Whether a player is an operator, who may join in any case.
pub fn is_operator(id: Uuid) -> bool {
    raw::server::access_get(access_list::OPERATOR, id, "").unwrap_or(false)
}

/// Who is in the game and has to leave as soon as only those on this list may be there: nobody if
/// the server lets those stay who are there already.
pub fn unlisted(listed: &[Uuid]) -> Result<Vec<Known>, Stop> {
    if !raw::server::whitelist_enforced().map_err(failed)? {
        return Ok(Vec::new());
    }
    let mut there = super::who::online()?;
    let is_listed = |id: Uuid| listed.iter().any(|one| one.to_u128() == id.to_u128());
    there.retain(|who| !is_listed(who.id) && !is_operator(who.id));
    Ok(there)
}

/// Whether a player is in the game.
pub fn is_online(id: Uuid) -> bool {
    Player::new(id).info().is_ok()
}
