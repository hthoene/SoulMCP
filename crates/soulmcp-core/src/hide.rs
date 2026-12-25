//! Keeps out of a text what no agent, or not every one, may read: passwords and other secrets for
//! all, addresses and private messages without the right `soulmcp.see.private`.
//!
//! It recognises names and forms, it does not understand texts. A password in the middle of a
//! sentence stays.

use std::net::{IpAddr, SocketAddr};

/// Parts of names whose values are secrets, without `-` and `_`.
const SECRETS: [&str; 11] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "webhook",
    "privatekey",
    "apikey",
    "accesskey",
    "credential",
    "authorization",
];
/// Commands of players whose words are passwords.
const LOGINS: [&str; 15] = [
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
    "email",
    "2fa",
    "totp",
    "pin",
];
/// Commands of players whose words are for somebody else.
const MESSAGES: [&str; 14] = [
    "msg", "tell", "w", "whisper", "m", "t", "pm", "dm", "message", "r", "reply", "mail", "emsg",
    "etell",
];
const HIDDEN: &str = "<hidden>";
const COMMAND: &str = " issued server command: /";

/// Whether the value of this name is a secret.
pub fn is_secret(name: &str) -> bool {
    let name = plain(name);
    SECRETS.iter().any(|part| name.contains(part)) || name == "key" || name == "pwd"
}

fn plain(name: &str) -> String {
    let letters = name.chars().filter(|c| !matches!(c, '-' | '_'));
    letters.map(|c| c.to_ascii_lowercase()).collect()
}

/// Whether a character shows nothing or changes how the ones around it are read.
pub fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Hides things in the texts of one answer. The same address gets the same number in all of them.
#[derive(Clone, Debug, Default)]
pub struct Hide {
    sees_private: bool,
    addresses: Vec<IpAddr>,
}

impl Hide {
    /// For a key that sees private data or not. Secrets are hidden in any case.
    pub fn new(sees_private: bool) -> Self {
        Self {
            sees_private,
            addresses: Vec::new(),
        }
    }

    /// A text without what is hidden and without invisible characters. Its lines stay.
    pub fn text(&mut self, text: &str) -> String {
        let seen: String = text
            .chars()
            .filter(|c| *c == '\n' || *c == '\t' || !is_invisible(*c))
            .collect();
        let text = words(&values(&self.command(&seen)));
        if self.sees_private {
            text
        } else {
            self.without_addresses(&text)
        }
    }

    /// Without what players have typed behind a command that logs in or writes to somebody.
    fn command(&self, text: &str) -> String {
        if let Some((who, line)) = text.split_once(COMMAND) {
            let (command, given) = line.split_once(' ').unwrap_or((line, ""));
            let name = command.rsplit(':').next().unwrap_or_default();
            let is_one = |all: &[&str]| all.contains(&name.to_ascii_lowercase().as_str());
            let is_hidden = is_one(&LOGINS) || !self.sees_private && is_one(&MESSAGES);
            if is_hidden && !given.is_empty() {
                return format!("{who}{COMMAND}{command} {HIDDEN}");
            }
        }
        // How plugins show private messages to the console: `[Steve -> Alex] hello`.
        if !self.sees_private
            && let Some((between, said)) =
                text.strip_prefix('[').and_then(|text| text.split_once(']'))
            && between.contains(" -> ")
            && !said.is_empty()
        {
            return format!("[{between}] {HIDDEN}");
        }
        text.to_owned()
    }

    fn without_addresses(&mut self, text: &str) -> String {
        let is_part = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
        let (mut out, mut rest) = (String::with_capacity(text.len()), text);
        while let Some(at) = rest.find(is_part) {
            let (before, run) = rest.split_at(at);
            let end = run.find(|c| !is_part(c)).unwrap_or(run.len());
            let (run, behind) = run.split_at(end);
            out.push_str(before);
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let is_inside = out.ends_with(is_word) || behind.starts_with(is_word);
            // The end of a sentence is no part of an address.
            let own = run.trim_end_matches(['.', ':']);
            match address(own).filter(|_| !is_inside) {
                Some(address) => {
                    out.push_str(&self.number(address));
                    out.push_str(run.get(own.len()..).unwrap_or_default());
                }
                None => out.push_str(run),
            }
            rest = behind;
        }
        out.push_str(rest);
        out
    }

    fn number(&mut self, address: IpAddr) -> String {
        let known = self.addresses.iter().position(|known| *known == address);
        let place = known.unwrap_or_else(|| {
            self.addresses.push(address);
            self.addresses.len() - 1
        });
        format!("<address {}>", place + 1)
    }
}

/// The address somebody could be found by, with a port or without.
fn address(text: &str) -> Option<IpAddr> {
    let address = text.parse::<IpAddr>().ok();
    let address = address.or_else(|| Some(text.parse::<SocketAddr>().ok()?.ip()))?;
    // `a::b` is an address, and much more often the name of something in a program.
    let is_name = address.is_ipv6() && !text.contains(|c: char| c.is_ascii_digit());
    let address = address.to_canonical();
    (!is_name && !address.is_loopback() && !address.is_unspecified()).then_some(address)
}

/// Without the values of secret names, and without logins in addresses of the web.
fn values(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find(['=', ':']) {
        let (before, behind) = rest.split_at(at);
        let (sign, behind) = behind.split_at(1);
        out.push_str(before);
        out.push_str(sign);
        rest = behind;
        if let Some(place) = behind.strip_prefix("//").filter(|_| sign == ":") {
            let end = place.find(|c: char| c.is_whitespace() || "/?#\"'<>".contains(c));
            let (host, _) = place.split_at(end.unwrap_or(place.len()));
            if let Some(login) = host.rfind('@') {
                out.push_str("//");
                out.push_str(HIDDEN);
                rest = place.get(login..).unwrap_or_default();
            }
            continue;
        }
        let named = before.trim_end_matches(['"', '\'', ' ']);
        let is_name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
        let name = named.rsplit(|c| !is_name(c)).next().unwrap_or_default();
        if !is_secret(name) {
            continue;
        }
        let (value, behind) = value(behind);
        // `key: minecraft:stone` is no secret, and nothing would be understood without it.
        let is_random = |text: &str| {
            let has = |what: fn(&char) -> bool| text.chars().any(|c| what(&c));
            text.len() >= 16 && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic)
        };
        if value.trim().is_empty() || plain(name) == "key" && !is_random(value) {
            continue;
        }
        if value.starts_with(' ') {
            out.push(' ');
        }
        out.push_str(HIDDEN);
        rest = behind;
    }
    out.push_str(rest);
    out
}

/// The value a text begins with, with the spaces before it, and what comes behind it.
fn value(text: &str) -> (&str, &str) {
    let from = text.len() - text.trim_start_matches(' ').len();
    let own = text.get(from..).unwrap_or_default();
    let until = |ends: &str, of: &str| {
        let end = of.find(|c: char| ends.contains(c) || c == '\n');
        end.unwrap_or(of.len())
    };
    let length = match own.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let inside = own.get(1..).unwrap_or_default();
            let end = 1 + until(&quote.to_string(), inside);
            end + usize::from(own.get(end..).is_some_and(|rest| rest.starts_with(quote)))
        }
        Some('[') => until("]", own),
        Some('{') => until("}", own),
        _ => {
            let ends = " \t,;&)}]\"'";
            let word = until(ends, own);
            let kind = own.get(..word).unwrap_or_default().to_ascii_lowercase();
            // `Authorization: Bearer abc`
            if matches!(kind.as_str(), "bearer" | "basic" | "bot") && own.len() > word {
                word + 1 + until(ends, own.get(word + 1..).unwrap_or_default())
            } else {
                word
            }
        }
    };
    text.split_at_checked(from + length).unwrap_or((text, ""))
}

/// Without secrets that are known by their form.
fn words(text: &str) -> String {
    let (mut out, mut is_next) = (String::with_capacity(text.len()), false);
    let ends = |c: char| c.is_whitespace() || "\"'`,;()[]".contains(c);
    for word in text.split_inclusive(ends) {
        let own = word.trim_end_matches(ends);
        let end = word.get(own.len()..).unwrap_or_default();
        let start = ["soulmcp_", "/webhooks/", "eyJ"].iter().find_map(|form| {
            let at = own.find(form)? + form.len();
            // The name of a file or a table is shorter.
            (own.len() >= at + 24).then_some(at)
        });
        if let Some(start) = start.or((is_next && own.len() >= 8).then_some(0)) {
            out.push_str(own.get(..start).unwrap_or_default());
            out.push_str(HIDDEN);
        } else {
            out.push_str(own);
        }
        out.push_str(end);
        is_next = own.eq_ignore_ascii_case("bearer");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(text: &str) -> String {
        Hide::new(false).text(text)
    }

    #[test]
    fn secrets_are_hidden_and_the_rest_stays() {
        let long = "a1".repeat(16);
        for (text, expected) in [
            (
                "db-password=abc, user=bob",
                "db-password=<hidden>, user=bob",
            ),
            ("password: abc", "password: <hidden>"),
            (
                "{\"apiKey\": \"a b\", \"n\": 1}",
                "{\"apiKey\": <hidden>, \"n\": 1}",
            ),
            ("secrets: [a, b] end", "secrets: <hidden>] end"),
            ("token = 'a", "token = <hidden>"),
            ("token=", "token="),
            (
                "Authorization: Bearer abc def",
                "Authorization: <hidden> def",
            ),
            (
                "https://x.de/?token=abc&a=1",
                "https://x.de/?token=<hidden>&a=1",
            ),
            (
                "mysql://root:pw@db.local/x mail@x.de",
                "mysql://<hidden>@db.local/x mail@x.de",
            ),
            ("No key: minecraft:stone", "No key: minecraft:stone"),
            ("Monkey: abc", "Monkey: abc"),
            ("password reset for Steve", "password reset for Steve"),
            (
                "Steve issued server command: /authme:login hunter2",
                "Steve issued server command: /authme:login <hidden>",
            ),
            (
                "Steve issued server command: /login",
                "Steve issued server command: /login",
            ),
            (
                "Steve issued server command: /give Steve stone",
                "Steve issued server command: /give Steve stone",
            ),
            ("a\u{202e}b\u{200b}c\nd", "abc\nd"),
        ] {
            assert_eq!(hidden(text), expected);
        }
        for text in [
            format!("key: {long}"),
            format!("got soulmcp_k1_{long}."),
            format!("sent with bearer {long}"),
            format!("https://discord.com/api/webhooks/1/{long}"),
        ] {
            let shown = Hide::new(true).text(&text);
            assert!(!shown.contains("a1a1") && shown.contains(HIDDEN), "{shown}");
        }
    }

    #[test]
    fn whoever_is_the_same_stays_the_same() {
        let mut hide = Hide::new(false);
        let text = "Steve[/198.51.100.7:51234] and Alex[/[2001:db8::7]:5] joined";
        let shown = "Steve[/<address 1>] and Alex[/[<address 2>]:5] joined";
        assert_eq!(hide.text(text), shown);
        assert_eq!(hide.text("banned 198.51.100.7."), "banned <address 1>.");
        for kept in [
            "1.21.4 at 10:20:30",
            "127.0.0.1:25565",
            "a::b and std::fmt",
            "at x.Bad.dead(Bad.java:7)",
        ] {
            assert_eq!(hide.text(kept), kept);
        }
        assert_eq!(Hide::new(true).text(text), text);
    }

    #[test]
    fn private_messages_need_a_right() {
        let lines = [
            "Steve issued server command: /msg Alex I live in Berlin",
            "[Steve -> Alex] I live in Berlin",
        ];
        for line in lines {
            assert!(!hidden(line).contains("Berlin"));
            assert_eq!(Hide::new(true).text(line), line);
        }
    }

    #[test]
    fn any_text_is_taken() {
        // Each start and end of odd texts, so that every sign once stands alone at an edge.
        for text in [
            "é=:'\"[{",
            "token='é",
            "key:\u{1f980}",
            "://@",
            "bearer é",
            "secret={é",
        ] {
            let ends: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
            for from in &ends {
                for to in ends.iter().filter(|to| *to >= from) {
                    hidden(&text[*from..*to]);
                }
                hidden(&text[*from..]);
            }
        }
    }
}
