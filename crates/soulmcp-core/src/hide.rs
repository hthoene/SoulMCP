//! Keeps out of a text what not every agent may read: passwords and other secrets, addresses and
//! private messages. Each has a [lock](crate::lock) that the owner of the server can lift.
//!
//! It recognises names and forms, it does not understand texts. A password in the middle of a
//! sentence stays.

mod typed;

use std::net::{IpAddr, SocketAddr};

use typed::{Commands, without_message};

/// Parts of names whose values are secrets, without `-` and `_`.
const SECRETS: [&str; 22] = [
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
    "cookie",
    "jwt",
    "sessionid",
    "sessionkey",
    "clientkey",
    "encryptionkey",
    "signingkey",
    "masterkey",
    "sharedkey",
    "licensekey",
    "licencekey",
];
/// Last words of names whose values are secrets: `db_pass`, but not `compass`.
const ENDS: [&str; 5] = ["pass", "pw", "pwd", "pin", "auth"];
/// What stands where something is hidden.
pub const HIDDEN: &str = "<hidden>";

/// Whether the value of this name is a secret.
pub fn is_secret(name: &str) -> bool {
    let whole = squeezed(name);
    let end = last_word(name).to_ascii_lowercase();
    SECRETS.iter().any(|part| whole.contains(part)) || whole == "key" || ENDS.contains(&&*end)
}

/// The last word of a name such as `db-pass`, `db_pass` or `dbPass`.
fn last_word(name: &str) -> &str {
    let mut start = 0;
    let mut before = ' ';
    for (at, c) in name.char_indices() {
        if matches!(c, '-' | '_' | '.' | ' ') {
            start = at + 1;
        } else if c.is_uppercase() && before.is_lowercase() {
            start = at;
        }
        before = c;
    }
    name.get(start..).unwrap_or_default()
}

fn squeezed(name: &str) -> String {
    let letters = name.chars().filter(|c| !matches!(c, '-' | '_'));
    letters.map(|c| c.to_ascii_lowercase()).collect()
}

/// Whether a character shows nothing or changes how the ones around it are read.
pub fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// What an agent has written, in one line for people: without what could dress it up as something
/// else.
pub fn plain(text: &str) -> String {
    let is_shown = |c: &char| !is_invisible(*c) && *c != '§';
    text.chars().filter(is_shown).collect()
}

/// What strangers have written, for agents: without colours and invisible characters. Its lines
/// stay.
pub fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '§' => drop(letters.next()),
            '\n' | '\t' => clean.push(letter),
            letter if is_invisible(letter) => {}
            letter => clean.push(letter),
        }
    }
    clean
}

/// The same in a single line of at most so many letters.
pub fn line(text: &str, most: usize) -> String {
    let clean = clean(text);
    let line = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or_default()),
        None => line,
    }
}

/// Hides things in the texts of one answer. The same address gets the same number in all of them.
#[derive(Clone, Debug, Default)]
pub struct Hide {
    sees_private: bool,
    shows_secrets: bool,
    commands: Commands,
    addresses: Vec<IpAddr>,
}

impl Hide {
    /// For a key that sees private data or not. Secrets are hidden.
    pub fn new(sees_private: bool) -> Self {
        Self {
            sees_private,
            ..Self::default()
        }
    }

    /// Whether private data stays.
    pub const fn sees_private(&self) -> bool {
        self.sees_private
    }

    /// Shows secrets, too, if somebody wants that.
    #[must_use]
    pub fn with_secrets(mut self, shows_secrets: bool) -> Self {
        self.shows_secrets = shows_secrets;
        self.commands.shows_logins = shows_secrets;
        self
    }

    /// Knows more commands than the usual ones: harmless ones, whose words everybody may see, and
    /// some for passwords, whose words are secrets.
    #[must_use]
    pub fn with_commands(mut self, shown: &[String], logins: &[String]) -> Self {
        self.commands = Commands::new(shown, logins);
        self.commands.shows_logins = self.shows_secrets;
        self
    }

    /// A text without what is hidden and without invisible characters. Its lines stay.
    pub fn text(&mut self, text: &str) -> String {
        let lines: Vec<_> = clean(text)
            .split('\n')
            .map(|line| self.line(line))
            .collect();
        let mut text = lines.join("\n");
        if !self.shows_secrets {
            text = words(&values(&text));
        }
        if self.sees_private {
            text
        } else {
            self.without_addresses(&text)
        }
    }

    /// A command as somebody has typed it, without what [`text`](Self::text) would hide of it in the
    /// line of the log.
    pub fn command(&mut self, typed: &str) -> String {
        const BEFORE: &str = "Somebody issued server command: ";
        let line = format!("{BEFORE}{}", typed.replace('\n', " "));
        let line = self.text(&line);
        line.strip_prefix(BEFORE).unwrap_or(&line).to_owned()
    }

    /// Without what a player has typed that is not for the reader.
    fn line(&self, line: &str) -> String {
        let command = self.commands.without_words(line, self.sees_private);
        command
            .or_else(|| without_message(line).filter(|_| !self.sees_private))
            .unwrap_or_else(|| line.to_owned())
    }

    /// Without the addresses somebody could be found by, each as its number.
    pub(crate) fn without_addresses(&mut self, text: &str) -> String {
        let is_part = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
        let (mut out, mut rest) = (String::with_capacity(text.len()), text);
        while let Some(at) = rest.find(is_part) {
            let (before, run) = rest.split_at(at);
            let end = run.find(|c| !is_part(c)).unwrap_or(run.len());
            let (mut run, behind) = run.split_at(end);
            out.push_str(before);
            let mut follows_word = out.ends_with(char::is_alphanumeric);
            let ends_in_word = behind.starts_with(char::is_alphanumeric);
            while let Some((from, to, address)) = find(run, follows_word, ends_in_word) {
                out.push_str(run.get(..from).unwrap_or_default());
                out.push_str(&self.number(address));
                run = run.get(to..).unwrap_or_default();
                follows_word = true;
            }
            out.push_str(run);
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

/// The first address in a run of its letters, and where it is. Something else may hang on it with a
/// `:`, as in `from:198.51.100.7` and `198.51.100.7:Steve`, but no letter of a word around the run.
fn find(run: &str, follows_word: bool, ends_in_word: bool) -> Option<(usize, usize, IpAddr)> {
    /// Signs `:` in the longest address with a port.
    const MOST: usize = 9;
    let colons = || run.match_indices(':').map(|(at, _)| at);
    std::iter::once(0)
        .chain(colons().map(|at| at + 1))
        .find_map(|start| {
            let ends = colons().chain([run.len()]).filter(|end| *end > start);
            let ends: Vec<_> = ends.take(MOST + 1).collect();
            ends.into_iter().rev().find_map(|end| {
                let own = run.get(start..end)?;
                // The end of a sentence is no part of an address.
                let from = start + own.len() - own.trim_start_matches('.').len();
                let to = start + own.trim_end_matches('.').len();
                // `Some::a1::b2` is a name in a program.
                let is_name = run.get(..from)?.ends_with("::");
                let is_inside =
                    from == 0 && follows_word || to == run.len() && ends_in_word || is_name;
                let address = address(run.get(from..to)?).filter(|_| !is_inside)?;
                Some((from, to, address))
            })
        })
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
        if value.trim().is_empty() || squeezed(name) == "key" && !is_random(value) {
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
pub(crate) fn value(text: &str) -> (&str, &str) {
    let from = text.len() - text.trim_start_matches(' ').len();
    let own = text.get(from..).unwrap_or_default();
    let until = |ends: &str, of: &str| {
        let end = of.find(|c: char| ends.contains(c) || c == '\n');
        end.unwrap_or(of.len())
    };
    let length = match own.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let inside = own.get(1..).unwrap_or_default();
            let mut is_escaped = false;
            let ends = |c: char| {
                let is_end = c == '\n' || c == quote && !is_escaped;
                is_escaped = c == '\\' && !is_escaped;
                is_end
            };
            let end = 1 + inside.find(ends).unwrap_or(inside.len());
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
pub(crate) fn words(text: &str) -> String {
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
            ("a\u{61c}b\u{180e}c\u{fe0f}d\u{e0100}§ce", "abcde"),
            ("db_pass: abc", "db_pass: <hidden>"),
            ("dbPass=abc", "dbPass=<hidden>"),
            ("MYSQL_PW=abc", "MYSQL_PW=<hidden>"),
            ("pin: 12, auth: abc", "pin: <hidden>, auth: <hidden>"),
            ("jwt=abc cookie: abc", "jwt=<hidden> cookie: <hidden>"),
            (
                "client_key=abc encryption-key: abc sessionId=abc",
                "client_key=<hidden> encryption-key: <hidden> sessionId=<hidden>",
            ),
            ("compass: north, author: Ann", "compass: north, author: Ann"),
            ("password: \"a\\\"rest\" end", "password: <hidden> end"),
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
    fn secrets_are_shown_only_when_that_lock_is_lifted() {
        let mut hide = Hide::new(false).with_secrets(true);
        hide = hide.with_commands(&[], &["unlock".to_owned()]);
        for shown in [
            "db-password=abc mysql://root:pw@db.local/x bearer a1a1a1a1",
            "Steve issued server command: /login hunter2",
            "Steve issued server command: /unlock hunter2",
        ] {
            assert_eq!(hide.text(shown), shown);
        }
        let private = "Steve issued server command: /msg Alex hello from 198.51.100.7";
        assert_eq!(
            hide.text(private),
            "Steve issued server command: /msg <hidden>"
        );
    }

    #[test]
    fn whoever_is_the_same_stays_the_same() {
        let mut hide = Hide::new(false);
        let text = "Steve[/198.51.100.7:51234] and Alex[/[2001:db8::7]:5] joined";
        let shown = "Steve[/<address 1>] and Alex[/[<address 2>]:5] joined";
        assert_eq!(hide.text(text), shown);
        assert_eq!(hide.text("banned 198.51.100.7."), "banned <address 1>.");
        for (text, shown) in [
            ("IP:198.51.100.7", "IP:<address 1>"),
            ("from:198.51.100.7", "from:<address 1>"),
            ("Ace:198.51.100.7:51234:tcp", "Ace:<address 1>:tcp"),
            ("198.51.100.7:Steve", "<address 1>:Steve"),
            ("198.51.100.7_1", "<address 1>_1"),
            ("ip:2001:db8::7:Steve", "ip:<address 2>:Steve"),
            ("198.51.100.7:1:2001:db8::7", "<address 1>:<address 2>"),
            ("...198.51.100.7...", "...<address 1>..."),
        ] {
            assert_eq!(hide.text(text), shown);
        }
        for kept in [
            "1.21.4 at 10:20:30",
            "v1.2.3.4",
            "Some::a1::b2",
            "127.0.0.1:25565",
            "a::b and std::fmt",
            "at x.Bad.dead(Bad.java:7)",
        ] {
            assert_eq!(hide.text(kept), kept);
        }
        assert_eq!(Hide::new(true).text(text), text);
    }

    #[test]
    fn a_line_stays_one() {
        assert_eq!(plain("a\nb\u{202e}c§4d\u{200b}é"), "abc4dé");
        assert_eq!(line("§ca\n b\u{7} \t\u{202e}c", 5), "a b c");
        assert_eq!(line("abcdé", 4), "abcd…");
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
            "é:1.2.3.4:é::1:",
            "é -> é]é",
            "é issued server command: /execute run é é",
            "password=\"\\\"é",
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

    #[test]
    fn letters_that_show_nothing_are_known() {
        let blank = "\u{34f}\u{115f}\u{1160}\u{17b4}\u{180b}\u{180f}\u{2800}\u{3164}\u{ffa0}\u{fffa}\u{1d173}";
        for letter in blank.chars() {
            assert!(is_invisible(letter), "{letter:?}");
        }
        assert_eq!(
            clean(&format!("a{blank}b \u{d55c}\u{3131}é")),
            "ab \u{d55c}\u{3131}é"
        );
    }
}
