//! The key of an agent.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::area::Area;
use crate::lock::Lock;
use crate::net::Net;
use crate::node::Entry;
use crate::settings::Settings;

/// What a key asks a person for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Confirm {
    /// For danger.
    #[default]
    Danger,
    /// For changes, too.
    All,
    /// For changes, too, once the agent has read text of strangers.
    AfterForeignText,
    /// For nothing. Only the console can choose it.
    Never,
}

impl Confirm {
    /// How much it asks for, the more the higher.
    pub const fn strictness(self) -> u8 {
        match self {
            Self::Never => 0,
            Self::Danger => 1,
            Self::AfterForeignText => 2,
            Self::All => 3,
        }
    }
}

/// How an agent sees its functions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Listing {
    /// All of them if its program loads descriptions only when it needs them, else a few.
    #[default]
    Auto,
    /// A few, and those with which it finds and calls the others.
    Short,
    /// All.
    All,
}

/// Limits of a single key in place of those of the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnLimits {
    /// Calls a minute.
    pub calls_a_minute: Option<u32>,
    /// Calls at the same time.
    pub calls_at_once: Option<u32>,
    /// Jobs that run at the same time.
    pub jobs_at_once: Option<u32>,
    /// Pictures a minute.
    pub pictures_a_minute: Option<u32>,
    /// Questions to people that wait at the same time.
    pub questions: Option<u32>,
    /// New questions to people a minute.
    pub questions_a_minute: Option<u32>,
    /// Megabytes in the log a day.
    pub log_mb_a_day: Option<u32>,
    /// Megabytes of files a day.
    pub files_mb_a_day: Option<u32>,
    /// Blocks a call changes.
    pub blocks_a_call: Option<u32>,
    /// Blocks it changes within an hour.
    pub blocks_an_hour: Option<u32>,
}

impl OwnLimits {
    /// None at all for what an agent does. What it writes into the log stays bounded.
    #[must_use]
    pub const fn lifted(self) -> Self {
        const NONE: Option<u32> = Some(0);
        Self {
            calls_a_minute: NONE,
            calls_at_once: NONE,
            jobs_at_once: NONE,
            pictures_a_minute: NONE,
            questions: NONE,
            questions_a_minute: NONE,
            files_mb_a_day: NONE,
            blocks_a_call: NONE,
            blocks_an_hour: NONE,
            log_mb_a_day: self.log_mb_a_day,
        }
    }

    /// Those of the settings again wherever there is none.
    #[must_use]
    pub fn put_back(self) -> Self {
        let bound = |own: Option<u32>| own.filter(|most| *most > 0);
        Self {
            calls_a_minute: bound(self.calls_a_minute),
            calls_at_once: bound(self.calls_at_once),
            jobs_at_once: bound(self.jobs_at_once),
            pictures_a_minute: bound(self.pictures_a_minute),
            questions: bound(self.questions),
            questions_a_minute: bound(self.questions_a_minute),
            files_mb_a_day: bound(self.files_mb_a_day),
            blocks_a_call: bound(self.blocks_a_call),
            blocks_an_hour: bound(self.blocks_an_hour),
            log_mb_a_day: self.log_mb_a_day,
        }
    }

    /// Whether one of these is wider than before, where those of the settings count for a key that has
    /// none of its own.
    pub fn is_wider_than(self, before: Self, settings: &Settings) -> bool {
        let all = &settings.limits;
        // 0 is no limit.
        let width = |own: Option<u32>, all: u32| match own.unwrap_or(all) {
            0 => u32::MAX,
            most => most,
        };
        let pairs = [
            (
                self.files_mb_a_day,
                before.files_mb_a_day,
                all.files_mb_a_day,
            ),
            (
                self.calls_a_minute,
                before.calls_a_minute,
                all.calls_a_minute,
            ),
            (self.calls_at_once, before.calls_at_once, all.calls_at_once),
            (self.jobs_at_once, before.jobs_at_once, all.jobs_at_once),
            (
                self.pictures_a_minute,
                before.pictures_a_minute,
                all.pictures_a_minute,
            ),
            (self.blocks_a_call, before.blocks_a_call, all.blocks_a_call),
            (
                self.blocks_an_hour,
                before.blocks_an_hour,
                all.blocks_an_hour,
            ),
            (self.questions, before.questions, all.questions),
            (
                self.questions_a_minute,
                before.questions_a_minute,
                all.questions_a_minute,
            ),
            (
                self.log_mb_a_day,
                before.log_mb_a_day,
                settings.log.key_mb_a_day,
            ),
        ];
        let is_wider = |(new, old, all)| width(new, all) > width(old, all);
        pairs.into_iter().any(is_wider)
    }
}

/// What the console has set at a key that a player has made. Only the console loosens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    /// It rests.
    Pause,
    /// What it asks a person for.
    Confirm,
    /// Its limits.
    Limits,
    /// What it was denied, or its level.
    Rights,
    /// Where it may build.
    Area,
}

/// The hash of a secret.
pub type Hash = [u8; 32];

/// The key of one agent. Its secret is known to the agent alone; here is its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// What the agent is called.
    pub name: String,
    /// The level its rights start with.
    pub level: String,
    /// What it may do more or less than the level.
    pub rights: Vec<Entry>,
    /// The only worlds it may touch, `event_*` for several; `None` for those of its rights.
    pub worlds: Option<Vec<String>>,
    /// The only place it may build in; `None` for all of its worlds.
    pub area: Option<Area>,
    /// The only functions it may have, by right: those that the player who has made it held
    /// themself. `None` for keys of the console.
    pub ceiling: Option<Vec<String>>,
    /// The player who has made it.
    pub by: Option<String>,
    /// What only the console loosens although a player has made the key.
    pub held: BTreeSet<Held>,
    /// The hash of its secret.
    pub hash: Hash,
    /// The hash of the secret before, and until when that still counts.
    pub before: Option<(Hash, u64)>,
    /// Whether it rests.
    pub is_paused: bool,
    /// When it ends, in seconds since 1970.
    pub ends: Option<u64>,
    /// The only addresses it may come from.
    pub addresses: Vec<Net>,
    /// The locks that are lifted for it. Only the console can do that.
    pub lifted: BTreeSet<Lock>,
    /// What it was told to ask a person for; [`asks`](Self::asks) is what counts.
    pub confirm: Confirm,
    /// Whether whoever sits at the program of the agent is asked, too, beside the game and the
    /// console. Only the console switches it on.
    pub asks_program: bool,
    /// How the agent sees its functions.
    pub listing: Listing,
    /// Limits it was given; [`limits`](Self::limits) are those that count.
    pub limits: OwnLimits,
    /// When it was made.
    pub made: u64,
}

impl Key {
    /// Whether the secret with this hash opens it at this time. Takes as long for a wrong one as for
    /// the right one.
    pub fn is_opened_by(&self, hash: &Hash, now: u64) -> bool {
        let before = self.before.filter(|(_, until)| now < *until);
        let is_now = is_same(hash, &self.hash);
        let is_before = before.is_some_and(|(before, _)| is_same(hash, &before));
        is_now | is_before
    }

    /// What it asks a person for.
    pub fn asks(&self) -> Confirm {
        if self.lifted.contains(&Lock::Questions) {
            return Confirm::Never;
        }
        self.confirm
    }

    /// Whether the console has given it something that no player can: a lifted lock, or a yes in the
    /// program of the agent.
    pub fn has_more(&self) -> bool {
        self.asks_program || !self.lifted.is_empty()
    }

    /// Its limits.
    pub fn limits(&self) -> OwnLimits {
        if self.lifted.contains(&Lock::Limits) {
            return self.limits.lifted();
        }
        self.limits
    }

    /// Whether it has ended.
    pub fn has_ended(&self, now: u64) -> bool {
        self.ends.is_some_and(|ends| ends <= now)
    }
}

/// The SHA-256 of a text. A secret has 256 random bits, so a slow hash would add nothing.
pub fn hash(text: &str) -> Hash {
    Sha256::digest(text.as_bytes()).into()
}

/// Compares without telling by the time it takes where the first difference is.
fn is_same(a: &Hash, b: &Hash) -> bool {
    let differ = a.iter().zip(b).fold(0, |all, (a, b)| all | (a ^ b));
    std::hint::black_box(differ) == 0
}

/// Bytes as text.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        // Writing into a text cannot fail.
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// The bytes of a hash that was written as text.
pub fn from_hex(text: &str) -> Option<Hash> {
    let digits: Vec<u8> = text
        .chars()
        .map(|c| c.to_digit(16)?.try_into().ok())
        .collect::<Option<_>>()?;
    let mut hash = Hash::default();
    let (pairs, rest) = digits.as_chunks::<2>();
    if pairs.len() != hash.len() || !rest.is_empty() {
        return None;
    }
    for (byte, [high, low]) in hash.iter_mut().zip(pairs) {
        *byte = high << 4 | low;
    }
    Some(hash)
}

/// The whole key as the agent shows it: `soulmcp_<id>_<secret>`.
pub fn whole(id: &str, secret: &str) -> String {
    format!("soulmcp_{id}_{secret}")
}

/// Id and secret of a whole key.
pub fn split(whole: &str) -> Option<(&str, &str)> {
    whole.strip_prefix("soulmcp_")?.split_once('_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_keys_come_back() {
        let hash = hash("a");
        assert_eq!(from_hex(&hex(&hash)), Some(hash));
        assert!(hex(&hash).starts_with("ca978112ca1bbdca"));
        for wrong in [
            "",
            "ca",
            "xy",
            &hex(&hash)[1..],
            &format!("{}00", hex(&hash)),
        ] {
            assert_eq!(from_hex(wrong), None);
        }
        assert_eq!(split(&whole("k1", "s_2")), Some(("k1", "s_2")));
        assert_eq!(split("k1_s"), None);
    }
}
