//! The lists of the server that say who may join.

use soulkit_server::sdk::abi::server::access_list;
use soulkit_server::sdk::{OfflinePlayer, Player, Uuid, raw, server};
use soulmcp_core::gate::now;
use soulmcp_core::players::{Ban, Banned};
use soulmcp_core::told::Stop;

use super::super::tick::failed;
use super::who::Known;

/// What is written down of a ban.
#[derive(Clone, Copy, Debug)]
pub struct Terms<'a> {
    /// Why.
    pub reason: &'a str,
    /// Who has done it, as `/banlist` shows it.
    pub by: &'a str,
    /// Until when, in seconds since 1970; `None` for ever.
    pub until: Option<u64>,
    /// Since when, in seconds since 1970; `None` from now on.
    pub since: Option<u64>,
}

/// Bans somebody. The server sends away whoever that is.
pub fn ban(who: &Banned, terms: Terms<'_>) -> Result<(), Stop> {
    let mut ban = server::Ban::new(terms.reason).by(terms.by);
    let millis = |seconds: u64| i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX);
    if let Some(until) = terms.until {
        ban = ban.until(millis(until));
    }
    if let Some(since) = terms.since {
        ban = ban.made(millis(since));
    }
    let done = match who {
        Banned::Player { id, name } => server::ban(Uuid::from_u128(*id), name, &ban),
        Banned::Address(address) => server::ban_ip(address, &ban),
    };
    done.map_err(failed)
}

/// Lifts a ban.
pub fn unban(who: &Banned) -> Result<(), Stop> {
    let done = match who {
        Banned::Player { id, .. } => OfflinePlayer::of(Uuid::from_u128(*id)).pardon(),
        Banned::Address(address) => server::pardon_ip(address),
    };
    done.map_err(failed)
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
    let now = now();
    // The server forgets one whose time is over when that player comes the next time.
    all.retain(|ban| ban.until.is_none_or(|until| until > now));
    Ok(all)
}

/// Whether only those on the whitelist may join.
pub fn is_whitelist_on() -> Result<bool, Stop> {
    server::whitelist_on().map_err(failed)
}

/// Switches that.
pub fn switch_whitelist(is_on: bool) -> Result<(), Stop> {
    server::set_whitelist_on(is_on).map_err(failed)
}

/// Puts a player on the whitelist, or takes them off.
pub fn whitelist(who: &Known, is_on: bool) -> Result<(), Stop> {
    let done = if is_on {
        server::add_to_whitelist(who.id, &who.name)
    } else {
        OfflinePlayer::of(who.id).set_whitelisted(false)
    };
    done.map_err(failed)
}

/// The ids on the whitelist, whether it is on or not.
pub fn whitelisted() -> Result<Vec<Uuid>, Stop> {
    let all = OfflinePlayer::whitelisted().map_err(failed)?;
    Ok(all.into_iter().map(|player| player.uuid).collect())
}

/// Whether a player is an operator, who may join in any case.
pub fn is_operator(id: Uuid) -> bool {
    OfflinePlayer::of(id).is_op().unwrap_or(false)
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
