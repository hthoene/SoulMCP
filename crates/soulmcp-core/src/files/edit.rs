//! The new content of a file: what an agent writes, brought together with what it could not see.

use super::mask::{Lost, Mask, Masked};
use crate::hide::HIDDEN;

/// Lines of a difference that are told.
const MOST_LINES: usize = 60;
/// Letters of such a line.
const MOST_LETTERS: usize = 200;

/// What an agent wants to write.
#[derive(Clone, Copy, Debug)]
pub enum Change<'a> {
    /// All of it.
    Whole(&'a str),
    /// Another text for a passage that is there once.
    Passage {
        /// The passage, as the agent has read it.
        old: &'a str,
        /// What comes in its place.
        new: &'a str,
    },
}

/// Why nothing is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoEdit {
    /// The passage is not there.
    Missing,
    /// It is there so many times.
    Several(usize),
    /// Something hidden cannot be put back.
    Lost(Lost),
}

impl NoEdit {
    /// Why, for the agent.
    pub fn why(self) -> String {
        match self {
            Self::Missing => {
                "Nothing has happened: this passage is not in the file. Read it again and \
                give the passage exactly as it stands there, with its spaces."
                    .to_owned()
            }
            Self::Several(count) => format!(
                "Nothing has happened: this passage is in the file {count} times. Give more of what \
                 stands around it."
            ),
            Self::Lost(lost) => lost.why(),
        }
    }
}

/// What becomes of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edited {
    /// The new content.
    pub text: String,
    /// The lines that are different, as the key may read them, with `-` and `+` in front and the
    /// number of the line. The first ones, if there are very many.
    pub lines: Vec<String>,
    /// How many lines go.
    pub gone: usize,
    /// How many lines come.
    pub come: usize,
    /// Whether the agent has written exactly what it reads there.
    pub is_same: bool,
    /// Whether it has written a value itself that would be hidden from it.
    pub has_secret: bool,
}

/// Whether all lines of a text end as Windows ends them.
fn is_of_windows(text: &str) -> bool {
    let ends = text.matches('\n').count();
    ends > 0 && text.matches("\r\n").count() == ends
}

/// Makes the new content of a file from the old one. `mask` makes one that has seen nothing yet.
pub fn edit(old: &str, change: Change<'_>, mask: impl Fn() -> Mask) -> Result<Edited, NoEdit> {
    let has_returns = is_of_windows(old);
    let plain = old.replace("\r\n", "\n");
    // A file with both kinds of ends shows the odd ones.
    let old = if has_returns { plain.as_str() } else { old };
    let masked = Masked::new(old, mask());
    let shown = masked.text();
    let new = match change {
        Change::Whole(new) => new.replace("\r\n", "\n"),
        Change::Passage { old, new } => {
            let old = old.replace("\r\n", "\n");
            // In what the key reads: otherwise it could find out what is hidden by trying.
            let count = if old.is_empty() {
                0
            } else {
                shown.matches(old.as_str()).count()
            };
            match count {
                0 => return Err(NoEdit::Missing),
                1 => shown.replacen(old.as_str(), &new.replace("\r\n", "\n"), 1),
                count => return Err(NoEdit::Several(count)),
            }
        }
    };
    let mut text = masked.restored(&new, mask()).map_err(NoEdit::Lost)?;
    let after = Masked::new(&text, mask()).text();
    let mut edited = difference(&shown, &after);
    edited.is_same = new == shown;
    // A line with something hidden that the agent did not leave as it reads it.
    let is_own = |(shown, written): (&str, &str)| shown != written && shown.contains(HIDDEN);
    edited.has_secret = after.split('\n').zip(new.split('\n')).any(is_own);
    if has_returns {
        text = text.replace('\n', "\r\n");
    }
    edited.text = text;
    Ok(edited)
}

/// Refuses to break a file that a program could not read then. What it says has nothing of the
/// content, which may be a secret.
pub fn is_whole(name: &str, old: &str, new: &str) -> Result<(), String> {
    // Where it breaks, and why.
    let toml = |text: &str| {
        let error = text.parse::<toml::Table>().err()?;
        let at = error.span().map_or(0, |span| span.start);
        let before = text.get(..at).unwrap_or(text);
        Some((before.matches('\n').count() + 1, error.message().to_owned()))
    };
    let json = |text: &str| {
        let error = serde_json::from_str::<serde::de::IgnoredAny>(text).err()?;
        Some((error.line(), "this is no JSON".to_owned()))
    };
    let breaks = |text: &str| match name.rsplit('.').next() {
        Some("toml") => toml(text),
        Some("json") => json(text),
        _ => None,
    };
    match breaks(new) {
        // One that was not whole before either stays as odd as it is.
        Some((line, why)) if old.is_empty() || breaks(old).is_none() => Err(format!(
            "Nothing has happened: {name} could not be read any more. Line {line}: {why}."
        )),
        _ => Ok(()),
    }
}

/// What becomes of a file whose new content is known already.
pub fn between(old: &str, new: String, mask: impl Fn() -> Mask) -> Edited {
    let shown = |text: &str| Masked::new(&text.replace("\r\n", "\n"), mask()).text();
    let before = shown(old);
    let mut edited = difference(&before, &shown(&new));
    edited.is_same = old == new && !before.contains(HIDDEN);
    edited.text = new;
    edited
}

/// What is different between two texts, without its text: everything between the first and the last
/// line that is.
fn difference(old: &str, new: &str) -> Edited {
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let start = old
        .iter()
        .zip(&new)
        .take_while(|(old, new)| old == new)
        .count();
    let most = old.len().min(new.len()) - start;
    let ends = old.iter().rev().zip(new.iter().rev()).take(most);
    let end = ends.take_while(|(old, new)| old == new).count();
    let (old, new) = (
        old.get(start..old.len() - end).unwrap_or_default(),
        new.get(start..new.len() - end).unwrap_or_default(),
    );
    // Lines in the middle that both have are no difference, as far as they are easy to find.
    let mut lines = Vec::new();
    let (mut at, mut gone, mut come) = (0, 0, 0);
    let numbered =
        |sign: char, number: usize, line: &str| format!("{sign}{} {line}", start + number + 1);
    for (number, line) in new.iter().enumerate() {
        let near = old.get(at..).unwrap_or_default().iter().take(200);
        let same = near
            .clone()
            .position(|old| old == line)
            .filter(|_| !line.trim().is_empty());
        if let Some(ahead) = same {
            for before in at..at + ahead {
                lines.push(numbered('-', before, old.get(before).unwrap_or(&"")));
            }
            gone += ahead;
            at += ahead + 1;
        } else {
            lines.push(numbered('+', number, line));
            come += 1;
        }
    }
    for (number, line) in old.iter().enumerate().skip(at) {
        lines.push(numbered('-', number, line));
        gone += 1;
    }
    let left = lines.len().saturating_sub(MOST_LINES);
    lines.truncate(MOST_LINES);
    for line in &mut lines {
        if let Some((end, _)) = line.char_indices().nth(MOST_LETTERS) {
            line.truncate(end);
            line.push('…');
        }
    }
    if left > 0 {
        lines.push(format!("… and {left} more"));
    }
    Edited {
        text: String::new(),
        lines,
        gone,
        come,
        ..Edited::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask() -> Mask {
        Mask::new("a.yml", false, false)
    }

    fn passage(text: &str, old: &str, new: &str) -> Result<Edited, NoEdit> {
        edit(text, Change::Passage { old, new }, mask)
    }

    #[test]
    fn a_passage_is_replaced_and_the_rest_stays_byte_for_byte() {
        let old = "a: 1\r\npassword: one\r\nb: 2\r\n";
        let edited = passage(old, "a: 1\npassword: <hidden>", "a: 3\npassword: <hidden>").unwrap();
        assert_eq!(edited.text, old.replace("a: 1", "a: 3"));
        assert_eq!(edited.lines, ["+1 a: 3", "-1 a: 1"]);
        assert_eq!((edited.gone, edited.come), (1, 1));
        assert_eq!(passage(old, "c: 1", "").unwrap_err(), NoEdit::Missing);
        assert_eq!(passage(old, "", "x").unwrap_err(), NoEdit::Missing);
        assert_eq!(passage(old, ":", "").unwrap_err(), NoEdit::Several(3));
        // Two secrets that look the same stay apart when something beside them changes.
        let twice = "a:\n  pw: one\n  n: 1\nb:\n  pw: two\n  n: 2";
        let edited = passage(twice, "n: 1", "n: 3").unwrap();
        assert_eq!(edited.text, twice.replace("n: 1", "n: 3"));
    }

    #[test]
    fn nobody_finds_a_secret_by_trying() {
        let text = "password: one";
        for guess in ["password: o", "one", "password: one"] {
            assert_eq!(passage(text, guess, "x").unwrap_err(), NoEdit::Missing);
        }
        assert!(matches!(
            passage(text, "password", "note"),
            Err(NoEdit::Lost(_))
        ));
    }

    #[test]
    fn a_right_guess_looks_like_a_wrong_one() {
        let text = "password: one\nport: 1";
        for guess in ["one", "two"] {
            let new = format!("password: {guess}");
            let edited = passage(text, "password: <hidden>", &new).unwrap();
            assert!(edited.has_secret && !edited.is_same, "{guess}");
            assert!(edited.lines.is_empty(), "{guess}");
        }
        let edited = passage(text, "port: 1", "port: 1").unwrap();
        assert!(edited.is_same && !edited.has_secret);
        assert!(!passage(text, "port: 1", "port: 2").unwrap().has_secret);
    }

    #[test]
    fn a_new_file_is_all_new() {
        let edited = edit("", Change::Whole("a\nb\n"), mask).unwrap();
        assert_eq!(
            (edited.text.as_str(), edited.come, edited.gone),
            ("a\nb\n", 2, 0)
        );
        let same = edit("a\n", Change::Whole("a\n"), mask).unwrap();
        assert_eq!((same.come, same.gone, same.lines.len()), (0, 0, 0));
    }

    #[test]
    fn nobody_breaks_a_file_that_was_whole() {
        let refused = is_whole("a.toml", "a = 1", "a = 1\ntoken = abc").unwrap_err();
        assert!(
            refused.contains("Line 2") && !refused.contains("abc"),
            "{refused}"
        );
        assert!(is_whole("a.toml", "a =", "a = 1\nb =").is_ok());
        assert!(is_whole("a.json", "", "{\"a\": 1}").is_ok());
        assert!(is_whole("a.json", "", "{\"a\": 1").is_err());
        assert!(is_whole("a.txt", "", "a = ").is_ok());
    }
}
