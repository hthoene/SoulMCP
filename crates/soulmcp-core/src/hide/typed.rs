//! What players have typed, as the log shows it: commands, and messages to somebody.
//!
//! Any plugin can have a command for messages or passwords, under any name. So this does not try to
//! know those: it knows the commands that carry neither, and of all others only the name stays.

use super::HIDDEN;

const COMMAND: &str = " issued server command: /";
/// Commands of the game whose words are no message to somebody and no password.
const HARMLESS: [&str; 78] = [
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
    "transfer",
    "trigger",
    "version",
    "waypoint",
    "weather",
    "whitelist",
    "worldborder",
    "xp",
];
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
}

impl Commands {
    pub(super) fn new(shown: &[String], logins: &[String]) -> Self {
        let own = |all: &[String]| all.iter().map(|name| own(name.trim())).collect();
        Self {
            shown: own(shown),
            logins: own(logins),
        }
    }

    /// A line without the words of a command, unless they may be seen. Passwords are never seen.
    pub(super) fn without_words(&self, line: &str, sees_private: bool) -> Option<String> {
        let (who, typed) = line.split_once(COMMAND)?;
        let end = self.shown(typed, sees_private);
        let (shown, hidden) = typed.split_at_checked(end)?;
        let is_hidden = !hidden.trim().is_empty();
        is_hidden.then(|| format!("{who}{COMMAND}{shown} {HIDDEN}"))
    }

    /// How much of what somebody has typed is shown.
    fn shown(&self, typed: &str, sees_private: bool) -> usize {
        let is_in = |known: &[&str], more: &[String], name: &str| {
            known.contains(&name) || more.iter().any(|one| one == name)
        };
        let mut from = 0;
        loop {
            let rest = typed.get(from..).unwrap_or_default();
            let (command, words) = rest.split_once(' ').unwrap_or((rest, ""));
            let (name, end) = (own(command), from + command.len());
            if is_in(&LOGINS, &self.logins, &name) {
                return end;
            }
            if !RUNNERS.contains(&name.as_str()) {
                let is_shown = sees_private || is_in(&HARMLESS, &self.shown, &name);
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
