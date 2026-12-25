//! Hides secrets in a file, line by line, and puts them back when an agent writes the file.
//!
//! What is hidden depends on names (`password: …`), also on those of the lines above: what stands
//! deeper below `tokens:`, in a section `[credentials]` or in a private key. So a file is always read
//! from its beginning, also if only the end of it is wanted.
//!
//! **Putting back** never guesses. A line with something hidden in it counts only as a whole, as it was
//! shown, and only where the secret would be hidden again. So nobody can have one put into a line
//! that shows it, or behind another address.

use std::iter::once;
use std::ops::Range;

use super::rules::original;
use crate::hide::{HIDDEN, Hide, is_invisible, is_secret, value, words};

/// How the lines of a file belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// `[section]` is about the lines below it.
    Sections,
    /// Anything else.
    Free,
}

/// What stands below a name.
#[derive(Clone, Copy, Debug)]
struct Below {
    /// How deep the name stands.
    indent: usize,
    /// What closes it, if something does.
    end: Option<char>,
}

/// Hides what a key may not read in the lines of one file, one after the other.
#[derive(Debug)]
pub struct Mask {
    form: Form,
    shows_secrets: bool,
    /// `None` if addresses are shown.
    addresses: Option<Hide>,
    is_in_key: bool,
    is_in_section: bool,
    below: Option<Below>,
}

/// A value that tells nothing.
fn is_plain(name: &str, value: &str) -> bool {
    let value = value.trim().trim_end_matches(',').trim_end();
    let inner = value.trim_matches(['"', '\'']);
    let known = [
        "true", "false", "yes", "no", "on", "off", "null", "none", "~", "[]", "{}",
    ];
    // `password-length = 8`, but not `password = 1234`.
    let is_size = || {
        let end = name.rsplit(['-', '_', '.']).next().unwrap_or_default();
        inner.len() <= 5 && inner.chars().all(|c| c.is_ascii_digit()) && !is_secret(end)
    };
    inner.is_empty() || known.contains(&inner.to_ascii_lowercase().as_str()) || is_size()
}

/// Whether a value could be a key and not the name of something.
fn is_random(text: &str) -> bool {
    let has = |what: fn(&char) -> bool| text.chars().any(|c| what(&c));
    text.len() >= 16 && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic)
}

/// Whether a file with this name has sections, which say of the lines below what they are.
pub fn has_sections(name: &str) -> bool {
    let name = original(name);
    let end = name.rsplit('.').next().unwrap_or_default();
    ["toml", "ini", "cfg", "conf", "cnf"].contains(&end)
}

impl Mask {
    /// For a file with this name.
    pub fn new(name: &str, shows_secrets: bool, sees_private: bool) -> Self {
        Self {
            form: if has_sections(name) {
                Form::Sections
            } else {
                Form::Free
            },
            shows_secrets,
            addresses: (!sees_private).then(|| Hide::new(false)),
            is_in_key: false,
            is_in_section: false,
            below: None,
        }
    }

    /// The next line without what is hidden. Letters nobody can see are shown by their number.
    pub fn line(&mut self, line: &str) -> String {
        let mut text = if self.shows_secrets {
            line.to_owned()
        } else {
            self.without_secrets(line)
        };
        if let Some(addresses) = &mut self.addresses {
            text = addresses.without_addresses(&text);
        }
        if text.contains(|c| c != '\t' && is_invisible(c)) {
            let letters = text.chars().map(|c| {
                if c != '\t' && is_invisible(c) {
                    format!("<u+{:04x}>", u32::from(c))
                } else {
                    c.to_string()
                }
            });
            text = letters.collect();
        }
        text
    }

    fn without_secrets(&mut self, line: &str) -> String {
        let own = line.trim();
        let indent = line.len() - line.trim_start().len();
        if self.is_in_key {
            self.is_in_key = !line.contains("-----END");
            return covered(line, once(indent..indent + own.len()));
        }
        if let Some(at) = line
            .find("-----BEGIN")
            .filter(|_| line.contains("PRIVATE KEY"))
        {
            let end = line.find("-----END");
            self.is_in_key = end.is_none();
            let end = end.map_or(line.len(), |end| {
                let behind = line.get(end + 8..).unwrap_or_default();
                behind
                    .find("-----")
                    .map_or(line.len(), |more| end + 8 + more + 5)
            });
            return covered(line, once(at..end));
        }
        if own.is_empty() {
            return line.to_owned();
        }
        if let Some(below) = self.below {
            let closes =
                below.end.is_some_and(|end| own.starts_with(end)) && indent <= below.indent;
            let is_inside = match below.end {
                Some(_) => !closes,
                None => indent > below.indent || indent == below.indent && own.starts_with("- "),
            };
            if is_inside {
                return all_of(line);
            }
            self.below = None;
            if closes {
                return line.to_owned();
            }
        }
        if self.form == Form::Sections
            && let Some(name) = section(own)
        {
            self.is_in_section = name
                .split('.')
                .any(|part| is_secret(part.trim_matches(['"', '\'', ' '])));
            return line.to_owned();
        }
        if self.is_in_section && !own.starts_with(['#', ';']) {
            return all_of(line);
        }
        let ranges = self.values(line, indent);
        words(&covered(line, ranges))
    }

    /// Where values of secret names stand in a line, and logins in addresses of the web.
    fn values(&mut self, line: &str, indent: usize) -> Vec<Range<usize>> {
        let mut hidden: Vec<Range<usize>> = Vec::new();
        let mut from = 0;
        while let Some(at) = line.get(from..).and_then(|rest| rest.find(['=', ':', '>'])) {
            let at = from + at;
            let (before, rest) = line.split_at(at);
            let behind = rest.get(1..).unwrap_or_default();
            from = at + 1;
            if let Some(place) = behind.strip_prefix("//").filter(|_| rest.starts_with(':')) {
                let end = place.find(|c: char| c.is_whitespace() || "/?#\"'<>".contains(c));
                let host = place.get(..end.unwrap_or(place.len())).unwrap_or_default();
                if let Some(login) = host.rfind('@') {
                    hidden.push(at + 3..at + 3 + login);
                    from = at + 3 + login;
                }
                continue;
            }
            let named = before.trim_end_matches(['"', '\'', ' ']);
            let is_name = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
            let start = named.rfind(|c| !is_name(c)).map_or(0, |at| {
                at + named
                    .get(at..)
                    .and_then(|rest| rest.chars().next())
                    .map_or(1, char::len_utf8)
            });
            let name = named.get(start..).unwrap_or_default();
            if !is_secret(name) {
                continue;
            }
            let ahead = named.get(..start).unwrap_or_default();
            if rest.starts_with('>') {
                // `<password>abc</password>`
                if ahead.ends_with('<') {
                    let end = behind.find("</").unwrap_or(behind.len());
                    if !is_plain(name, behind.get(..end).unwrap_or_default()) {
                        hidden.push(from..from + end);
                    }
                    from += end;
                }
                continue;
            }
            let own = behind.trim();
            // `tokens:` and `tokens: |` are about the lines below.
            let without_comment = own.split(" #").next().unwrap_or_default().trim_end();
            let opens = match without_comment {
                "" | "|" | ">" | "|-" | ">-" | "|+" | ">+" | "=" => Some(None),
                "{" => Some(Some('}')),
                "[" => Some(Some(']')),
                "\"\"\"" | "'''" => Some(without_comment.chars().next()),
                _ => None,
            };
            if let Some(end) = opens {
                self.below = Some(Below { indent, end });
                break;
            }
            let is_first = ahead.chars().all(|c| "\"'-#/; \t".contains(c) || c == '.')
                || ahead
                    .trim_start()
                    .chars()
                    .all(|c| is_name(c) || ".\"'-#/;".contains(c));
            let is_quoted = own.starts_with(['"', '\'']);
            let is_group = own.starts_with(['[', '{']);
            let length =
                if is_first && !is_quoted && !is_group && !line.trim_start().starts_with('{') {
                    // Without quotes a password goes to the end of the line, spaces and all.
                    behind.trim_end().len()
                } else if ahead.contains('{') && !is_quoted && !is_group {
                    behind.find([',', '}']).unwrap_or(behind.len())
                } else {
                    value(behind).0.len() + usize::from(is_group)
                };
            let own = behind.get(..length).unwrap_or(behind);
            let is_name_of_thing = name.eq_ignore_ascii_case("key") && !is_random(own.trim());
            if !is_name_of_thing && !is_plain(name, own) {
                let blank = own.len() - own.trim_start().len();
                hidden.push(from + blank..from + own.len());
            }
            from += own.len();
        }
        hidden
    }
}

/// The name of a section such as `[database.login]`.
fn section(line: &str) -> Option<&str> {
    let line = line.split(" #").next()?.trim_end();
    let name = line.strip_prefix('[')?.strip_suffix(']')?;
    Some(name.trim_start_matches('[').trim_end_matches(']'))
}

/// A line with these parts hidden.
fn covered(line: &str, parts: impl IntoIterator<Item = Range<usize>>) -> String {
    let (mut out, mut at) = (String::with_capacity(line.len()), 0);
    for part in parts.into_iter().filter(|part| !part.is_empty()) {
        out.push_str(line.get(at..part.start).unwrap_or_default());
        out.push_str(HIDDEN);
        at = part.end;
    }
    out.push_str(line.get(at..).unwrap_or_default());
    out
}

/// A line of which only a name stays: `discord: <hidden>`, `- <hidden>`.
fn all_of(line: &str) -> String {
    let own = line.trim_start();
    let start = line.len() - own.len();
    let is_name = |c: char| c.is_alphanumeric() || "-_.\"' ".contains(c);
    let sign = own
        .find([':', '='])
        .filter(|at| own.get(..*at).is_some_and(|name| name.chars().all(is_name)));
    let from = match sign {
        Some(at) => at + 1,
        None if own.starts_with("- ") => 2,
        None => 0,
    };
    let rest = own.get(from..).unwrap_or_default();
    if rest.trim().is_empty() || ["{", "[", "}", "]", "},", "],", "[]", "{}"].contains(&rest.trim())
    {
        return line.to_owned();
    }
    let from = start + from + rest.len() - rest.trim_start().len();
    covered(line, once(from..line.trim_end().len()))
}

/// Whether something in a line stands for something else: `<hidden>`, `<address 2>`, `<u+200b>`.
fn has_mark(line: &str) -> bool {
    line.match_indices('<').any(|(at, _)| {
        let rest = line.get(at + 1..).unwrap_or_default();
        let inside = rest.split_once('>').map_or("", |(inside, _)| inside);
        inside == "hidden"
            || inside
                .strip_prefix("address ")
                .is_some_and(|number| number.parse::<u32>().is_ok())
            || inside
                .strip_prefix("u+")
                .is_some_and(|number| u32::from_str_radix(number, 16).is_ok())
    })
}

/// A line whose addresses have no numbers: those change if one before it is gone.
fn unnumbered(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((before, behind)) = rest.split_once("<address ") {
        out.push_str(before);
        out.push_str("<address>");
        rest = behind.split_once('>').map_or("", |(_, behind)| behind);
    }
    out.push_str(rest);
    out
}

/// A text as a key reads it, with the text itself.
#[derive(Clone, Debug)]
pub struct Masked<'a> {
    /// Its lines, each as it is shown and as it is.
    lines: Vec<(String, &'a str)>,
}

/// Why something hidden cannot be put back: the number of the line it stands in, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// There was no such line, or the rest of it is another one.
    Unknown(usize),
    /// There were several that look the same and are not.
    Several(usize),
    /// It would not be hidden there any more.
    Shown(usize),
}

impl Lost {
    /// Why, for the agent.
    pub fn why(self) -> String {
        let (Self::Unknown(line) | Self::Several(line) | Self::Shown(line)) = self;
        let why = match self {
            Self::Unknown(_) => {
                "has something hidden in it, such as <hidden>. That stands for the old value only \
                 in a line that is otherwise as it was. Leave such a line as it is, or give the \
                 whole new value"
            }
            Self::Several(_) => {
                "has something hidden in it, and several lines looked like this one. Change only \
                 a passage with old and new, and leave these lines out of it"
            }
            Self::Shown(_) => {
                "has something hidden in it that would be readable there. It has to stay where it is"
            }
        };
        format!("Nothing has happened: line {line} of the new text {why}.")
    }
}

impl<'a> Masked<'a> {
    /// Hides what `mask`, which has seen nothing yet, finds in a text.
    pub fn new(text: &'a str, mut mask: Mask) -> Self {
        let lines = text.split('\n').map(|line| (mask.line(line), line));
        Self {
            lines: lines.collect(),
        }
    }

    /// The text as it is shown.
    pub fn text(&self) -> String {
        let lines: Vec<_> = self.lines.iter().map(|(shown, _)| shown.as_str()).collect();
        lines.join("\n")
    }

    /// The text an agent means who has written this one, with what is hidden put back. `mask` is
    /// one that has seen nothing yet.
    pub fn restored(&self, new: &str, mut mask: Mask) -> Result<String, Lost> {
        let new: Vec<_> = new.split('\n').collect();
        let is_same = |(old, new): &(&(String, &str), &&str)| old.0 == **new;
        let start = self.lines.iter().zip(&new).take_while(is_same).count();
        let most = self.lines.len().min(new.len()) - start;
        let ends = self.lines.iter().rev().zip(new.iter().rev());
        let end = ends.take(most).take_while(is_same).count();
        let mut lines = Vec::with_capacity(new.len());
        let mut back = Vec::new();
        for (at, line) in new.iter().enumerate() {
            let own = if at < start {
                self.lines.get(at)
            } else if at >= new.len() - end {
                self.lines.get(self.lines.len() - (new.len() - at))
            } else if has_mark(line) {
                Some(self.same(line, at + 1)?)
            } else {
                None
            };
            if let Some((shown, own)) = own
                && shown != own
            {
                // The agent may have moved it to another depth.
                let blank = |text: &str| text.len() - text.trim_start().len();
                let indent = line.get(..blank(line)).unwrap_or_default();
                lines.push(format!(
                    "{indent}{}",
                    own.get(blank(own)..).unwrap_or_default()
                ));
                back.push((at, *line));
            } else {
                lines.push((*line).to_owned());
            }
        }
        let mut back = back.into_iter().peekable();
        for (at, line) in lines.iter().enumerate() {
            let shown = mask.line(line);
            if let Some((_, wanted)) = back.next_if(|(number, _)| *number == at)
                && unnumbered(&shown) != unnumbered(wanted)
            {
                return Err(Lost::Shown(at + 1));
            }
        }
        Ok(lines.join("\n"))
    }

    /// The old line that looks like this one, whose number is only for the error.
    fn same(&self, line: &str, number: usize) -> Result<&(String, &'a str), Lost> {
        let line = line.trim();
        let mut all = self.lines.iter().filter(|(shown, _)| shown.trim() == line);
        let first = all.next().ok_or(Lost::Unknown(number))?;
        if all.any(|(_, own)| own.trim() != first.1.trim()) {
            return Err(Lost::Several(number));
        }
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(name: &str) -> Mask {
        Mask::new(name, false, false)
    }

    fn shown(name: &str, text: &str) -> String {
        Masked::new(text, mask(name)).text()
    }

    #[test]
    fn secrets_in_files_are_hidden_and_settings_stay() {
        for (name, text, expected) in [
            (
                "a.yml",
                "password: correct horse battery",
                "password: <hidden>",
            ),
            ("a.yml", "password: a # b", "password: <hidden>"),
            ("a.yml", "  - token: abc", "  - token: <hidden>"),
            (
                "a.yml",
                "login: {user: a, password: b c, x: 1}",
                "login: {user: a, password: <hidden>, x: 1}",
            ),
            (
                "a.yml",
                "tokens:\n  discord: abc\n  - def\nport: 1",
                "tokens:\n  discord: <hidden>\n  - <hidden>\nport: 1",
            ),
            (
                "a.yml",
                "secret: |\n  ab\n\n  cd\nx: y",
                "secret: |\n  <hidden>\n\n  <hidden>\nx: y",
            ),
            (
                "a.yml",
                "passwords:\n- a\n- b\nx: y",
                "passwords:\n- <hidden>\n- <hidden>\nx: y",
            ),
            (
                "a.toml",
                "[db.credentials]\nuser = 'a'\n# note\n[web]\nport = 1",
                "[db.credentials]\nuser = <hidden>\n# note\n[web]\nport = 1",
            ),
            (
                "a.toml",
                "tokens = [\n'a',\n]\nx = 1",
                "tokens = [\n<hidden>\n]\nx = 1",
            ),
            (
                "a.toml",
                "secret = \"\"\"\nab\n\"\"\"\nx = 1",
                "secret = \"\"\"\n<hidden>\n\"\"\"\nx = 1",
            ),
            (
                "a.toml",
                "#rcon-min-password-length = 8",
                "#rcon-min-password-length = 8",
            ),
            (
                "a.properties",
                "rcon.password=a b",
                "rcon.password=<hidden>",
            ),
            ("a.properties", "rcon.password=", "rcon.password="),
            (
                "a.properties",
                "require-password=true",
                "require-password=true",
            ),
            (
                "a.json",
                "  \"apiKey\": \"a b\",",
                "  \"apiKey\": <hidden>,",
            ),
            (
                "a.json",
                "{\"password\":\"x\",\"n\":1}",
                "{\"password\":<hidden>,\"n\":1}",
            ),
            (
                "a.json",
                "\"tokens\": {\n  \"a\": \"b\"\n},\n\"n\": 1",
                "\"tokens\": {\n  \"a\": <hidden>\n},\n\"n\": 1",
            ),
            (
                "a.xml",
                "<password>abc</password>",
                "<password><hidden></password>",
            ),
            (
                "a.yml",
                "url: mysql://root:pw@db.local/x",
                "url: mysql://<hidden>@db.local/x",
            ),
            (
                "a.yml",
                "-----BEGIN PRIVATE KEY-----\nMII\n-----END PRIVATE KEY-----\nx: y",
                "<hidden>\n<hidden>\n<hidden>\nx: y",
            ),
            (
                "a.yml",
                "at: 198.51.100.7\nb: §aHi",
                "at: <address 1>\nb: §aHi",
            ),
            ("a.yml", "a: b\u{202e}c", "a: b<u+202e>c"),
            ("a.yml", "key: minecraft:stone", "key: minecraft:stone"),
        ] {
            assert_eq!(shown(name, text), expected, "{text}");
        }
        let all = Mask::new("a.yml", true, true);
        let text = "password: a\nat: 198.51.100.7";
        assert_eq!(Masked::new(text, all).text(), text);
    }

    fn written(old: &str, new: &str) -> Result<String, Lost> {
        Masked::new(old, mask("a.yml")).restored(new, mask("a.yml"))
    }

    #[test]
    fn hidden_values_survive_a_write() {
        let old = "a:\n  password: one\n  port: 1\nb:\n  password: two\n  port: 2\nip: 198.51.100.7\nip2: 198.51.100.8";
        let as_shown = shown("a.yml", old);
        assert!(!as_shown.contains("one") && !as_shown.contains("198"));
        assert_eq!(written(old, &as_shown).unwrap(), old);
        // Another line is another one, a new one comes, and one goes.
        let new = as_shown.replace("port: 1", "port: 3\n  host: x");
        assert_eq!(
            written(old, &new).unwrap(),
            old.replace("port: 1", "port: 3\n  host: x")
        );
        let new = as_shown.replace("ip: <address 1>\n", "");
        assert_eq!(
            written(old, &new).unwrap(),
            old.replace("ip: 198.51.100.7\n", "")
        );
        // A new password is one.
        let new = as_shown.replacen("<hidden>", "new", 1);
        assert_eq!(written(old, &new).unwrap(), old.replace("one", "new"));
        // What a file itself has written stays.
        assert_eq!(
            written("x: <hidden> y", "x: <hidden> y\nz: 1").unwrap(),
            "x: <hidden> y\nz: 1"
        );
    }

    #[test]
    fn a_secret_goes_nowhere_else() {
        let old = "url: mysql://a:b@db.local/x\npassword: one\nmotd: hello\ntokens:\n  x: two";
        let as_shown = shown("a.yml", old);
        for (from, to, why) in [
            ("db.local", "evil.example", Lost::Unknown(1)),
            ("motd: hello", "motd: <hidden>", Lost::Unknown(3)),
            (
                "password: <hidden>",
                "password2: <hidden>",
                Lost::Unknown(2),
            ),
            // The name above it is what hides it.
            ("tokens:", "names:", Lost::Shown(5)),
        ] {
            assert_eq!(written(old, &as_shown.replace(from, to)), Err(why));
        }
        let twice = "a:\n  pw: one\n  n: 1\nb:\n  pw: two\n  n: 2";
        let new = shown("a.yml", twice)
            .replace("n: 1", "n: 3")
            .replace("n: 2", "n: 4");
        assert_eq!(written(twice, &new).unwrap_err(), Lost::Several(5));
    }

    #[test]
    fn any_text_is_taken() {
        for text in [
            "é=:'\"[{",
            "token='é",
            "secret={é",
            "<password>é",
            "tokens: [",
            "://@é",
            "[é",
            "- ",
            "password=é =",
        ] {
            let ends: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
            for from in &ends {
                for to in ends.iter().filter(|to| *to >= from) {
                    let part = &text[*from..*to];
                    let lines = format!("{part}\n {part}\n{part}");
                    let as_shown = shown("a.toml", &lines);
                    let masked = Masked::new(&lines, mask("a.toml"));
                    let back = masked.restored(&as_shown, mask("a.toml"));
                    assert_eq!(back.unwrap(), lines);
                }
            }
        }
    }
}
