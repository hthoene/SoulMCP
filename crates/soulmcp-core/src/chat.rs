//! The chat as far as agents may read it: the last lines, in memory only, and only while a key may
//! read them.

use std::collections::VecDeque;
use std::sync::Arc;

/// Something that was said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// When, in seconds since 1970.
    pub at: u64,
    /// The name of whoever has said it.
    pub by: String,
    /// The player's id; `None` for an agent.
    pub player: Option<u128>,
    /// Whom it was for, if not for everybody. Then it is private.
    pub to: Option<String>,
    /// What was said.
    pub text: String,
    /// What the client of the player has signed it with. Only with that a message can be taken back.
    pub signature: Option<Arc<[u8]>>,
}

/// The last lines, each with a number that goes up.
#[derive(Debug)]
pub struct Chat {
    lines: VecDeque<(u64, Said)>,
    /// Since when it is kept, in seconds since 1970; `None` while nobody may read it.
    since: Option<u64>,
    next: u64,
    most: usize,
}

/// Which lines somebody wants.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted<'a> {
    /// Whether private ones are among them.
    pub sees_private: bool,
    /// Only those behind this number, the oldest first.
    pub after: Option<u64>,
    /// Only those before this number.
    pub before: Option<u64>,
    /// Only those from this time on.
    pub since: Option<u64>,
    /// Only those of whoever has this name or id.
    pub by: Option<&'a str>,
    /// Only those with this text in them.
    pub text: Option<&'a str>,
    /// How many.
    pub limit: usize,
    /// How long all texts may be together; one is there in any case.
    pub bytes: usize,
}

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The lines with their numbers, the oldest first.
    pub lines: Vec<(u64, Said)>,
    /// What to give as `before` for older ones, if there are some.
    pub older: Option<u64>,
    /// What to give as `after` for those that come later.
    pub last: u64,
    /// Whether there are later ones already.
    pub is_more: bool,
}

impl Default for Chat {
    fn default() -> Self {
        Self::new()
    }
}

impl Chat {
    /// Nothing is kept yet.
    pub const fn new() -> Self {
        Self {
            lines: VecDeque::new(),
            since: None,
            next: 0,
            most: 0,
        }
    }

    /// Keeps up to so many lines from now on. What is there already stays.
    pub fn begin(&mut self, now: u64, most: usize) {
        self.since.get_or_insert(now);
        // Numbers go on after a restart, so that an agent that asks for later ones than its last
        // does not wait for ever. Nobody says something each second for so long that they meet.
        self.next = self.next.max(now);
        self.most = most;
        self.shorten();
    }

    /// Keeps nothing any more, and forgets all there is.
    pub fn rest(&mut self) {
        self.since = None;
        self.lines = VecDeque::new();
    }

    /// Forgets what was private.
    pub fn forget_private(&mut self) {
        self.lines.retain(|(_, said)| said.to.is_none());
    }

    /// Forgets with what messages were signed.
    pub fn forget_signatures(&mut self) {
        for (_, said) in &mut self.lines {
            said.signature = None;
        }
    }

    /// The message with this number, if it can be taken back.
    pub fn signed(&self, number: u64, sees_private: bool) -> Option<&Said> {
        let place = self
            .lines
            .binary_search_by_key(&number, |line| line.0)
            .ok()?;
        let said = &self.lines.get(place)?.1;
        let is_seen = sees_private || said.to.is_none();
        (is_seen && said.signature.is_some()).then_some(said)
    }

    /// Notes that a message was taken back.
    pub fn is_deleted(&mut self, number: u64) {
        let place = self.lines.binary_search_by_key(&number, |line| line.0);
        if let Some((_, said)) = place.ok().and_then(|place| self.lines.get_mut(place)) {
            said.signature = None;
        }
    }

    /// Since when it is kept.
    pub const fn since(&self) -> Option<u64> {
        self.since
    }

    /// Keeps a line. The oldest one goes if there are too many.
    pub fn keep(&mut self, said: Said) {
        if self.since.is_some() {
            self.lines.push_back((self.next, said));
            self.next += 1;
            self.shorten();
        }
    }

    fn shorten(&mut self) {
        let more = self.lines.len().saturating_sub(self.most);
        self.lines.drain(..more);
    }

    /// Finds lines. `show` makes of a text what the reader may see, and only that is searched:
    /// otherwise what is hidden could be guessed.
    pub fn find(&self, wanted: &Wanted<'_>, mut show: impl FnMut(&str) -> String) -> Found {
        let part = wanted.text.map(str::to_lowercase);
        let is_by = |said: &Said, by: &str| {
            let id = soulkit::uuid::read(by);
            said.by.eq_ignore_ascii_case(by) || id.is_some() && said.player == id
        };
        let mut fits = |(number, said): &(u64, Said)| {
            let is_wanted = (wanted.sees_private || said.to.is_none())
                && wanted.after.is_none_or(|after| *number > after)
                && wanted.before.is_none_or(|before| *number < before)
                && wanted.since.is_none_or(|since| said.at >= since)
                && wanted.by.is_none_or(|by| is_by(said, by));
            if !is_wanted {
                return None;
            }
            let text = show(&said.text);
            let has_part = |part: &String| text.to_lowercase().contains(part);
            part.as_ref().is_none_or(has_part).then(|| {
                let said = Said {
                    text,
                    ..said.clone()
                };
                (*number, said)
            })
        };
        let last = self.next.saturating_sub(1);
        let mut room = Room {
            lines: wanted.limit,
            bytes: wanted.bytes,
            is_empty: true,
        };
        if wanted.after.is_some() {
            let mut lines = Vec::new();
            for line in self.lines.iter().filter_map(&mut fits) {
                if !room.takes(&line.1) {
                    let last = lines.last().map_or(last, |(number, _)| *number);
                    return Found {
                        lines,
                        older: None,
                        last,
                        is_more: true,
                    };
                }
                lines.push(line);
            }
            return Found {
                lines,
                older: None,
                last,
                is_more: false,
            };
        }
        let (mut lines, mut older) = (Vec::new(), None);
        for line in self.lines.iter().rev().filter_map(&mut fits) {
            if !room.takes(&line.1) {
                older = lines.last().map(|(number, _): &(u64, Said)| *number);
                break;
            }
            lines.push(line);
        }
        lines.reverse();
        Found {
            lines,
            older,
            last,
            is_more: false,
        }
    }
}

/// How much an answer still takes.
struct Room {
    lines: usize,
    bytes: usize,
    is_empty: bool,
}

impl Room {
    fn takes(&mut self, said: &Said) -> bool {
        // Names, times and the fields around them.
        let bytes = said.text.len() + said.by.len() + 100;
        let fits = self.lines > 0 && (self.is_empty || bytes <= self.bytes);
        if fits {
            self.lines -= 1;
            self.bytes = self.bytes.saturating_sub(bytes);
            self.is_empty = false;
        }
        fits
    }
}

/// Whether a message that so many of all players get is public: all of them, or all but the few who
/// ignore somebody. The channel of a group reaches less, and in doubt a message is private.
pub fn is_public(reading: usize, all: usize) -> bool {
    let left_out = all.saturating_sub(reading);
    left_out == 0 || reading > 1 && left_out <= (all / 10).max(1)
}

/// A command with which players say something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed<'a> {
    /// For everybody, if they may use the command with this name.
    Everybody(&'static str, &'a str),
    /// For the one named here.
    Private(String, &'a str),
}

/// What somebody says with a command line, which comes without its `/`. Many plugins have messages
/// of their own, so this knows more names than the game has.
pub fn typed(line: &str) -> Option<Typed<'_>> {
    let (command, rest) = line.trim().split_once(' ')?;
    let command = command.rsplit(':').next()?.to_ascii_lowercase();
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let private = |to: &str, text| Some(Typed::Private(to.to_owned(), text));
    match command.as_str() {
        "me" => Some(Typed::Everybody("me", rest)),
        "say" => Some(Typed::Everybody("say", rest)),
        "teammsg" | "tm" => private("their team", rest),
        "r" | "reply" => private("whoever wrote to them last", rest),
        "msg" | "tell" | "w" | "whisper" | "m" | "pm" | "dm" | "message" => {
            let (to, text) = rest.split_once(' ')?;
            private(to, text.trim())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(at: u64, by: &str, to: Option<&str>, text: &str) -> Said {
        Said {
            at,
            by: by.to_owned(),
            player: Some(7),
            to: to.map(str::to_owned),
            text: text.to_owned(),
            signature: None,
        }
    }

    #[test]
    fn a_signed_message_is_taken_back_once() {
        let mut chat = Chat::new();
        chat.begin(100, 9);
        chat.keep(said(1, "Steve", None, "a"));
        for to in [None, Some("Alex")] {
            chat.keep(Said {
                signature: Some([7; 256].into()),
                ..said(1, "Steve", to, "b")
            });
        }
        let can = |chat: &Chat, private| {
            [99, 100, 101, 102, 103].map(|at| chat.signed(at, private).is_some())
        };
        assert_eq!(can(&chat, false), [false, false, true, false, false]);
        assert_eq!(can(&chat, true), [false, false, true, true, false]);
        chat.is_deleted(101);
        assert_eq!(can(&chat, true), [false, false, false, true, false]);
        chat.forget_signatures();
        assert_eq!(can(&chat, true), [false; 5]);
    }

    fn all() -> Wanted<'static> {
        Wanted {
            limit: 100,
            bytes: 10_000,
            ..Wanted::default()
        }
    }

    fn texts(chat: &Chat, wanted: &Wanted<'_>) -> Vec<String> {
        let found = chat.find(wanted, str::to_owned);
        let lines = found.lines.into_iter();
        lines.map(|(_, said)| said.text).collect()
    }

    #[test]
    fn nothing_is_kept_unless_somebody_may_read_it() {
        let mut chat = Chat::new();
        chat.keep(said(1, "Steve", None, "a"));
        assert_eq!(texts(&chat, &all()), [""; 0]);
        chat.begin(100, 2);
        for text in ["b", "c", "d"] {
            chat.keep(said(101, "Steve", None, text));
        }
        assert_eq!(texts(&chat, &all()), ["c", "d"]);
        chat.begin(200, 1);
        assert_eq!((chat.since(), chat.lines.len()), (Some(100), 1));
        chat.rest();
        assert!(chat.since().is_none() && texts(&chat, &all()).is_empty());
    }

    #[test]
    fn private_lines_need_the_right() {
        let mut chat = Chat::new();
        chat.begin(1, 10);
        chat.keep(said(1, "Steve", None, "hello"));
        chat.keep(said(2, "Steve", Some("Alex"), "I live in Berlin"));
        assert_eq!(texts(&chat, &all()), ["hello"]);
        let sees_private = Wanted {
            sees_private: true,
            ..all()
        };
        assert_eq!(texts(&chat, &sees_private).len(), 2);
        chat.forget_private();
        assert_eq!(texts(&chat, &sees_private), ["hello"]);
    }

    #[test]
    fn pages_go_both_ways_and_leave_nothing_out() {
        let mut chat = Chat::new();
        chat.begin(1, 10);
        for number in 0..7 {
            chat.keep(said(number, "Steve", None, &number.to_string()));
        }
        let three = Wanted { limit: 3, ..all() };
        let found = chat.find(&three, str::to_owned);
        assert_eq!(texts(&chat, &three), ["4", "5", "6"]);
        let before = Wanted {
            before: found.older,
            ..three
        };
        assert_eq!(texts(&chat, &before), ["1", "2", "3"]);
        let after = Wanted {
            after: found.older.map(|number| number - 4),
            ..three
        };
        let found = chat.find(&after, str::to_owned);
        assert_eq!(texts(&chat, &after), ["1", "2", "3"]);
        assert!(found.is_more);
        let rest = Wanted {
            after: Some(found.last),
            ..three
        };
        assert_eq!(texts(&chat, &rest), ["4", "5", "6"]);
        let found = chat.find(&rest, str::to_owned);
        assert!(!found.is_more);
        let later = Wanted {
            after: Some(found.last),
            ..three
        };
        assert_eq!(texts(&chat, &later), [""; 0]);
        chat.keep(said(9, "Steve", None, "new"));
        assert_eq!(texts(&chat, &later), ["new"]);
        let short = Wanted { bytes: 0, ..all() };
        assert_eq!(texts(&chat, &short), ["new"]);
    }

    #[test]
    fn only_what_is_shown_is_searched() {
        let mut chat = Chat::new();
        chat.begin(1, 10);
        chat.keep(said(5, "Steve", None, "Come to 198.51.100.7"));
        let search = |text, by| {
            let wanted = Wanted {
                text: Some(text),
                by: Some(by),
                ..all()
            };
            let found = chat.find(&wanted, |text| text.replace("198.51.100.7", "?"));
            found.lines.len()
        };
        assert_eq!(search("come", "steve"), 1);
        assert_eq!(search("COME", "00000000000000000000000000000007"), 1);
        assert_eq!(search("198", "steve"), 0);
        assert_eq!(search("come", "Alex"), 0);
    }

    #[test]
    fn a_channel_is_not_public() {
        for (reading, all) in [(0, 0), (1, 1), (4, 4), (3, 4), (18, 20), (90, 100)] {
            assert!(is_public(reading, all), "{reading} of {all}");
        }
        for (reading, all) in [(1, 2), (2, 4), (10, 20), (17, 20), (89, 100)] {
            assert!(!is_public(reading, all), "{reading} of {all}");
        }
    }

    #[test]
    fn commands_say_something_too() {
        let private = |to: &str, text| Some(Typed::Private(to.to_owned(), text));
        for (line, expected) in [
            ("me waves", Some(Typed::Everybody("me", "waves"))),
            ("minecraft:say hi", Some(Typed::Everybody("say", "hi"))),
            ("tell Alex  hello you", private("Alex", "hello you")),
            ("W Alex hello", private("Alex", "hello")),
            ("tm at the gate", private("their team", "at the gate")),
            ("r yes", private("whoever wrote to them last", "yes")),
            ("msg Alex", None),
            ("me", None),
            ("me  ", None),
            ("login hunter2", None),
            ("", None),
        ] {
            assert_eq!(typed(line), expected, "{line}");
        }
    }
}
