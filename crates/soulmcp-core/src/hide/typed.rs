//! What players have typed, as the log shows it: commands, and messages to somebody.
//!
//! Any plugin can have a command for messages or passwords, under any name. So this does not try to
//! know those: it knows the commands that carry neither, and of all others only the name stays.

use super::HIDDEN;

const COMMAND: &str = " issued server command: /";
/// Commands of the game whose words are no message to somebody and no password.
const HARMLESS: [&str; 77] = [
    "?",
    "advancement",
    "attribute",
    "banlist",
    "clear",
    "clone",
    "damage",
    "data",
    "datapack",
    "debug",
    "defaultgamemode",
    "deop",
    "difficulty",
    "effect",
    "enchant",
    "execute",
    "experience",
    "fill",
    "fillbiome",
    "forceload",
    "function",
    "gamemode",
    "gamerule",
    "give",
    "help",
    "item",
    "jfr",
    "kill",
    "list",
    "locate",
    "loot",
    "op",
    "pardon",
    "pardon-ip",
    "particle",
    "perf",
    "place",
    "playsound",
    "plugins",
    "publish",
    "random",
    "recipe",
    "reload",
    "return",
    "ride",
    "rotate",
    "save-all",
    "save-off",
    "save-on",
    "schedule",
    "scoreboard",
    "seed",
    "setblock",
    "setidletimeout",
    "setworldspawn",
    "soulshale",
    "spawnpoint",
    "spectate",
    "spreadplayers",
    "stop",
    "stopsound",
    "stopwatch",
    "summon",
    "tag",
    "team",
    "teleport",
    "tick",
    "time",
    "tp",
    "tps",
    "trigger",
    "version",
    "waypoint",
    "weather",
    "whitelist",
    "worldborder",
    "xp",
];
/// Some of them, which plugins have too, with messages behind them: only with one of these words at
/// this place it is the command of the game.
const FORMS: [(&str, usize, &[&str]); 4] = [
    ("list", 0, &["uuids"]),
    ("tag", 1, &["add", "remove", "list"]),
    (
        "team",
        0,
        &["add", "join", "leave", "modify", "list", "empty", "remove"],
    ),
    ("trigger", 1, &["add", "set"]),
];
/// How plugins tell that somebody has typed a command: `Steve executed command: /home`.
const TYPING: [&str; 20] = [
    "command",
    "enter",
    "entered",
    "enters",
    "execute",
    "executed",
    "executes",
    "issue",
    "issued",
    "issues",
    "perform",
    "performed",
    "performs",
    "ran",
    "run",
    "runs",
    "typed",
    "types",
    "used",
    "uses",
];
/// What stands before a command that nobody has typed, but that is explained.
const EXPLAINED: [&str; 4] = ["usage", "syntax", "example", "examples"];
/// Commands of players whose words are passwords.
const LOGINS: [&str; 18] = [
    "login",
    "l",
    "log",
    "register",
    "reg",
    "unregister",
    "changepassword",
    "changepass",
    "cp",
    "password",
    "pass",
    "setpassword",
    "auth",
    "captcha",
    "email",
    "2fa",
    "totp",
    "pin",
];
/// Commands that run another one behind the word `run`.
const RUNNERS: [&str; 2] = ["execute", "return"];
/// What stands between the two of a private message, wherever that is in a line.
const BETWEEN: [&str; 2] = ["->", "→"];
const WHISPERS: [&str; 3] = [" whispers to ", " whispered to ", " whisper to "];

/// The name of a command without its plugin: `login` for `authme:login`.
fn own(command: &str) -> String {
    let name = command.rsplit(':').next().unwrap_or_default();
    name.trim_start_matches('/').to_ascii_lowercase()
}

/// The commands whose words are treated otherwise than those of unknown ones.
#[derive(Clone, Debug, Default)]
pub(super) struct Commands {
    /// Harmless ones beside those of the game.
    shown: Vec<String>,
    /// Those for passwords beside the usual ones.
    logins: Vec<String>,
    /// Whether the words behind those are shown.
    pub(super) shows_logins: bool,
}

impl Commands {
    pub(super) fn new(shown: &[String], logins: &[String]) -> Self {
        let own = |all: &[String]| all.iter().map(|name| own(name.trim())).collect();
        Self {
            shown: own(shown),
            logins: own(logins),
            shows_logins: false,
        }
    }

    /// A line without the words of a command, unless they may be seen.
    pub(super) fn without_words(&self, line: &str, sees_private: bool) -> Option<String> {
        if let Some((who, typed)) = line.split_once(COMMAND) {
            let start = who.len() + COMMAND.len();
            return self.cut(line, start, typed, sees_private);
        }
        // Plugins tell of commands in forms of their own: `[Spy] Steve: /msg Alex hello`.
        line.match_indices('/').find_map(|(at, _)| {
            let (before, typed) = (line.get(..at)?, line.get(at + 1..)?);
            let command = typed.split(' ').next()?.trim_start_matches('/');
            let is_part = |c: char| c.is_alphanumeric() || "_-:.".contains(c);
            let begins = before.is_empty() || before.ends_with([' ', '"', '\'', '`', '(', ':']);
            if !begins || command.is_empty() || !command.chars().all(is_part) {
                return None;
            }
            let is_login = self.is_login(&own(command));
            let is_typed = is_login || is_typed(before);
            is_typed.then(|| self.cut(line, at + 1, typed, sees_private))?
        })
    }

    /// A line without the hidden words of what is typed in it from `start` on, if there are any.
    fn cut(&self, line: &str, start: usize, typed: &str, sees_private: bool) -> Option<String> {
        let end = start + self.shown(typed, sees_private);
        let (shown, hidden) = line.split_at_checked(end)?;
        (!hidden.trim().is_empty()).then(|| format!("{shown} {HIDDEN}"))
    }

    fn is_login(&self, name: &str) -> bool {
        LOGINS.contains(&name) || self.logins.iter().any(|login| login == name)
    }

    /// Whether everybody may see the words behind a command.
    fn is_harmless(&self, name: &str, words: &str) -> bool {
        if self.shown.iter().any(|shown| shown == name) {
            return true;
        }
        let form = FORMS.iter().find(|(command, ..)| *command == name);
        let fits = form.is_none_or(|(_, place, known)| {
            let word = words.split_whitespace().nth(*place).unwrap_or_default();
            known.contains(&word)
        });
        fits && HARMLESS.contains(&name)
    }

    /// How much of what somebody has typed is shown.
    fn shown(&self, typed: &str, sees_private: bool) -> usize {
        let mut from = 0;
        loop {
            let rest = typed.get(from..).unwrap_or_default();
            let (command, words) = rest.split_once(' ').unwrap_or((rest, ""));
            let (name, end) = (own(command), from + command.len());
            if self.is_login(&name) {
                return if self.shows_logins { typed.len() } else { end };
            }
            if !RUNNERS.contains(&name.as_str()) {
                let is_shown = sees_private || self.is_harmless(&name, words);
                return if is_shown { typed.len() } else { end };
            }
            // What counts is the command that is run.
            let run = if words.starts_with("run ") {
                Some(0)
            } else {
                words.find(" run ").map(|at| at + 1)
            };
            let Some(run) = run else {
                return typed.len();
            };
            from = end + 1 + run + "run ".len();
        }
    }
}

/// Whether what stands before a command says that somebody has typed it: a name with a sign as before
/// something said, or a word such as `executed`.
fn is_typed(before: &str) -> bool {
    let is_sign = |c: char| ":»>|→›])".contains(c);
    let before = before.trim_end_matches([' ', '"', '\'', '`', '(']);
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let words = before.split_whitespace().rev().map(|word| {
        let word = word.trim_matches(|c| !is_part(c));
        word.to_lowercase()
    });
    let mut words = words.filter(|word| !word.is_empty());
    let last = words.next().unwrap_or_default();
    let is_said = before.ends_with(is_sign) && !last.is_empty();
    // `Steve used the command /home`
    let is_told =
        TYPING.contains(&&*last) || last == "the" && words.any(|word| TYPING.contains(&&*word));
    (is_said || is_told) && !EXPLAINED.contains(&&*last)
}

/// A line without what somebody writes to somebody else: `[Steve -> Alex] hello`,
/// `Steve whispers to Alex: hello`.
pub(super) fn without_message(line: &str) -> Option<String> {
    let arrows = BETWEEN.iter().flat_map(|sign| {
        let all = line.match_indices(sign);
        all.map(|(at, sign)| (at, at + sign.len(), true))
    });
    let whispers = WHISPERS.iter().flat_map(|sign| {
        let all = line.match_indices(sign);
        all.map(|(at, sign)| (at, at + sign.len(), false))
    });
    let mut all: Vec<_> = arrows.chain(whispers).collect();
    all.sort_unstable();
    all.into_iter().find_map(|(from, to, is_arrow)| {
        let (before, behind) = (line.get(..from)?.trim_end(), line.get(to..)?);
        let sender = before.split_whitespace().next_back().unwrap_or_default();
        let is_part = |c: char| c.is_alphanumeric() || c == '_';
        let start = behind.find(is_part)?;
        let receiver = behind.get(start..)?;
        let end = receiver
            .find(|c: char| c.is_whitespace() || "]:»>)|".contains(c))
            .unwrap_or(receiver.len());
        let (receiver, said) = receiver.split_at(end);
        // An arrow also stands between versions, types and files.
        let is_name = |word: &str| {
            let word = word.trim_matches(|c| !is_part(c));
            word.chars().all(is_part) && word.contains(char::is_alphabetic)
        };
        if is_arrow && !(is_name(receiver) && (before.is_empty() || is_name(sender))) {
            return None;
        }
        let words = said.trim_start_matches(|c: char| c == ' ' || "]:»>)|".contains(c));
        let shown = line.len() - words.len();
        let shown = line.get(..shown).filter(|_| !words.is_empty())?;
        Some(format!("{} {HIDDEN}", shown.trim_end()))
    })
}

#[cfg(test)]
mod tests {
    use super::super::Hide;

    /// What a line becomes behind `Ann issued server command: /`.
    fn typed(hide: &mut Hide, typed: &str) -> String {
        let shown = hide.text(&format!("Ann issued server command: /{typed}"));
        let (_, shown) = shown.split_once("command: /").unwrap();
        shown.to_owned()
    }

    #[test]
    fn only_words_of_harmless_commands_are_shown() {
        let mut hide = Hide::new(false);
        for shown in [
            "give Ann stone 3",
            "minecraft:tp Ann Ben",
            "execute as @s run time set day",
            "return 5",
            "party",
        ] {
            assert_eq!(typed(&mut hide, shown), shown);
        }
        for (given, shown) in [
            ("teammsg secret", "teammsg <hidden>"),
            ("party chat secret", "party <hidden>"),
            ("helpop secret", "helpop <hidden>"),
            ("minecraft:msg Ben secret", "minecraft:msg <hidden>"),
            ("auth secret", "auth <hidden>"),
            (" login secret", " <hidden>"),
            (
                "execute as @s run msg Ben secret",
                "execute as @s run msg <hidden>",
            ),
            (
                "execute run execute at @s run tm secret run time",
                "execute run execute at @s run tm <hidden>",
            ),
        ] {
            assert_eq!(typed(&mut hide, given), shown);
        }
    }

    #[test]
    fn a_command_plugins_have_too_is_shown_only_in_the_form_of_the_game() {
        let mut hide = Hide::new(false);
        for shown in [
            "team join red Ann",
            "tag Ann add winner",
            "trigger home set 2",
            "list uuids",
            "list",
        ] {
            assert_eq!(typed(&mut hide, shown), shown);
        }
        for (given, shown) in [
            ("team chat secret", "team <hidden>"),
            ("team msg secret", "team <hidden>"),
            ("minecraft:team secret", "minecraft:team <hidden>"),
            ("tag secret", "tag <hidden>"),
            ("trigger secret", "trigger <hidden>"),
            ("list secret", "list <hidden>"),
            ("transfer 198.51.100.7", "transfer <hidden>"),
        ] {
            assert_eq!(typed(&mut hide, given), shown);
        }
    }

    #[test]
    fn a_command_is_known_behind_a_name_too() {
        for (line, shown) in [
            (
                "[Spy] Steve: /msg Alex secret",
                "[Spy] Steve: /msg <hidden>",
            ),
            (
                "[Spy] ~Steve » /team chat secret",
                "[Spy] ~Steve » /team <hidden>",
            ),
            ("Steve ran /party chat secret", "Steve ran /party <hidden>"),
            (
                "Steve used the command \"/tm secret\"",
                "Steve used the command \"/tm <hidden>",
            ),
        ] {
            assert_eq!(Hide::new(false).text(line), shown);
            assert_eq!(Hide::new(true).text(line), line);
        }
        for (line, shown) in [
            ("[Spy] Steve: /login secret", "[Spy] Steve: /login <hidden>"),
            (
                "Steve executed command: /authme:login secret",
                "Steve executed command: /authme:login <hidden>",
            ),
            (
                "wrong: Steve tried /register secret",
                "wrong: Steve tried /register <hidden>",
            ),
        ] {
            for sees_private in [false, true] {
                assert_eq!(Hide::new(sees_private).text(line), shown);
            }
        }
        for kept in [
            "[Spy] Steve: /give Alex stone",
            "Usage: /party chat <message>",
            "Type /party help for more",
            "Steve ran /home",
            "Loaded: /srv/world in 3 s",
            "read in 5 ms / 3 files",
        ] {
            assert_eq!(Hide::new(false).text(kept), kept);
        }
    }

    #[test]
    fn passwords_stay_hidden_from_those_who_see_private_words() {
        let mut hide = Hide::new(true);
        assert_eq!(typed(&mut hide, "party chat hello"), "party chat hello");
        for name in ["auth", "setpassword", "captcha", "authme:login"] {
            assert_eq!(
                typed(&mut hide, &format!("{name} secret")),
                format!("{name} <hidden>")
            );
        }
    }

    #[test]
    fn operators_name_more_commands() {
        let more = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        let (shown, logins): (Vec<_>, Vec<_>) = (more(&["/warp", "//set"]), more(&["Unlock"]));
        let mut hide = Hide::new(false).with_commands(&shown, &logins);
        assert_eq!(typed(&mut hide, "warp home"), "warp home");
        assert_eq!(typed(&mut hide, "/set stone"), "/set stone");
        let mut hide = Hide::new(true).with_commands(&shown, &logins);
        assert_eq!(typed(&mut hide, "unlock secret"), "unlock <hidden>");
    }

    #[test]
    fn private_messages_are_known_by_their_form() {
        for (line, shown) in [
            ("[Steve -> Alex] secret", "[Steve -> Alex] <hidden>"),
            (
                "[MSG] [Steve -> Alex] secret",
                "[MSG] [Steve -> Alex] <hidden>",
            ),
            ("Steve -> Alex: secret", "Steve -> Alex: <hidden>"),
            ("[~Steve→me] secret", "[~Steve→me] <hidden>"),
            (
                "Steve whispers to Alex: secret",
                "Steve whispers to Alex: <hidden>",
            ),
            ("-> [Red] <Steve> secret", "-> [Red] <hidden>"),
            (
                "a line\nSteve -> Alex: secret",
                "a line\nSteve -> Alex: <hidden>",
            ),
        ] {
            assert_eq!(Hide::new(false).text(line), shown);
            assert_eq!(Hide::new(true).text(line), line);
        }
        for kept in [
            "Upgraded 1.21.4 -> 26.4.1 in 3 s",
            "java.util.List -> my.Type: failed",
            "  --> src/main.rs:3:5",
            "[Steve -> Alex]",
        ] {
            assert_eq!(Hide::new(false).text(kept), kept);
        }
    }
}
