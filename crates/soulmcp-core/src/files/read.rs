//! Parts of a text file. All of it goes through [`Mask`] from the beginning, line by line, and only
//! what is wanted stays in memory.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read};

use super::mask::Mask;

/// Bytes of a line. Longer ones are no text people have written.
const MOST_LINE: u64 = 1 << 20;
/// Bytes that are looked through for one answer: some seconds.
pub const MOST_READ: u64 = 256 << 20;

/// Which lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// The first one, from 1. A negative number counts from the end: -20 begins with the last 20.
    pub from: i64,
    /// Bytes of that line that are left out.
    pub skip: usize,
    /// How many lines.
    pub lines: usize,
    /// How many bytes they have together.
    pub bytes: usize,
}

/// Lines of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// The number of the first one.
    pub from: u64,
    /// The lines.
    pub lines: Vec<String>,
    /// If there are more: the number of the next line, and how much of it was here already.
    pub next: Option<(u64, usize)>,
    /// How many lines the file has, if its end was seen.
    pub all: Option<u64>,
    /// Whether something in it was no text in UTF-8 and is shown as `\u{fffd}`.
    pub is_damaged: bool,
}

/// Why nothing can be read.
#[derive(Debug)]
pub enum NoText {
    /// It is something else.
    Binary,
    /// A line has no end.
    Endless,
    /// The end is too far.
    TooLong,
    /// The system.
    Failed(io::Error),
}

impl From<io::Error> for NoText {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// The lines of a text, one after the other, each without its end.
#[derive(Debug)]
pub struct Lines<R> {
    from: BufReader<R>,
    line: Vec<u8>,
    read: u64,
    /// Whether something was no text in UTF-8.
    pub is_damaged: bool,
}

impl<R: Read> Lines<R> {
    /// Those of a file.
    pub fn new(from: R) -> Self {
        Self {
            from: BufReader::with_capacity(64 << 10, from),
            line: Vec::new(),
            read: 0,
            is_damaged: false,
        }
    }

    /// The next one; `None` at the end.
    pub fn next_line(&mut self) -> Result<Option<String>, NoText> {
        self.line.clear();
        let mut part = (&mut self.from).take(MOST_LINE + 1);
        let length = part.read_until(b'\n', &mut self.line)?;
        if length == 0 {
            return Ok(None);
        }
        self.read += length as u64;
        if self.read > MOST_READ {
            return Err(NoText::TooLong);
        }
        if self.line.contains(&0) {
            return Err(NoText::Binary);
        }
        if self.line.last() == Some(&b'\n') {
            self.line.pop();
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
        } else if length as u64 > MOST_LINE {
            return Err(NoText::Endless);
        }
        Ok(Some(
            match String::from_utf8(std::mem::take(&mut self.line)) {
                Ok(line) => line,
                Err(wrong) => {
                    self.is_damaged = true;
                    String::from_utf8_lossy(wrong.as_bytes()).into_owned()
                }
            },
        ))
    }
}

/// Reads lines of a file as `mask`, which has seen nothing yet, shows them.
pub fn read(file: impl Read, wanted: Wanted, mut mask: Mask) -> Result<Part, NoText> {
    let mut lines = Lines::new(file);
    let from_end = usize::try_from(wanted.from.unsigned_abs()).unwrap_or(usize::MAX);
    let from = u64::try_from(wanted.from).unwrap_or_default().max(1);
    let mut part = Part {
        from,
        ..Part::default()
    };
    // Whoever wants the end gets it from here, once it is reached.
    let (mut last, mut last_bytes) = (VecDeque::new(), 0);
    let (mut number, mut bytes) = (0, 0);
    while let Some(line) = lines.next_line()? {
        number += 1;
        let line = mask.line(&line);
        if wanted.from < 0 {
            last_bytes += line.len() + 1;
            last.push_back(line);
            while last.len() > from_end || last_bytes > wanted.bytes && last.len() > 1 {
                last_bytes -= last.pop_front().map_or(0, |line| line.len() + 1);
            }
        } else if number >= from {
            let skip = if number == from { wanted.skip } else { 0 };
            let skip = line.ceil_char_boundary(skip.min(line.len()));
            let own = line.get(skip..).unwrap_or_default();
            let room = wanted.bytes.saturating_sub(bytes);
            if part.lines.len() >= wanted.lines || own.len() > room && !part.lines.is_empty() {
                part.next = Some((number, 0));
                part.is_damaged = lines.is_damaged;
                return Ok(part);
            }
            let end = own.floor_char_boundary(room.min(own.len()));
            bytes += end + 1;
            part.lines
                .push(own.get(..end).unwrap_or_default().to_owned());
            if end < own.len() {
                part.next = Some((number, skip + end));
                part.is_damaged = lines.is_damaged;
                return Ok(part);
            }
        }
    }
    if wanted.from < 0 {
        part.from = number - last.len() as u64 + 1;
        part.lines = last.into();
        if let [line] = part.lines.as_mut_slice() {
            let end = line.floor_char_boundary(wanted.bytes.min(line.len()));
            if end < line.len() {
                line.truncate(end);
                part.next = Some((part.from, end));
            }
        }
    }
    part.all = Some(number);
    part.is_damaged = lines.is_damaged;
    Ok(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, from: i64, skip: usize, lines: usize, bytes: usize) -> Part {
        let wanted = Wanted {
            from,
            skip,
            lines,
            bytes,
        };
        read(text.as_bytes(), wanted, Mask::new("a.yml", false, false)).unwrap()
    }

    #[test]
    fn a_file_is_read_in_parts_and_hidden_from_its_beginning() {
        let text = "tokens:\r\n  a: x\r\n  b: y\r\nport: 1\r\n";
        let first = part(text, 1, 0, 2, 100);
        assert_eq!(first.lines, ["tokens:", "  a: <hidden>"]);
        assert_eq!((first.next, first.all), (Some((3, 0)), None));
        let rest = part(text, 3, 0, 9, 100);
        assert_eq!(rest.lines, ["  b: <hidden>", "port: 1"]);
        assert_eq!((rest.next, rest.all), (None, Some(4)));
        let end = part(text, -2, 0, 9, 100);
        assert_eq!((end.from, end.lines), (3, rest.lines));
        assert_eq!(part(text, 9, 0, 9, 100).lines, [] as [&str; 0]);
        assert_eq!(part("", -5, 0, 9, 100).lines, [] as [&str; 0]);
    }

    #[test]
    fn a_long_line_comes_in_pieces() {
        let text = format!("{}é\nend", "a".repeat(9));
        let first = part(&text, 1, 0, 9, 10);
        assert_eq!((first.lines[0].len(), first.next), (9, Some((1, 9))));
        let rest = part(&text, 1, 9, 9, 10);
        assert_eq!(
            (rest.lines, rest.next),
            (vec!["é".to_owned(), "end".to_owned()], None)
        );
        let last = part(&text, -1, 0, 9, 2);
        assert_eq!(
            (last.lines, last.next),
            (vec!["en".to_owned()], Some((2, 2)))
        );
    }

    #[test]
    fn what_is_no_text_is_not_read() {
        let all = Wanted {
            from: 1,
            skip: 0,
            lines: 9,
            bytes: 99,
        };
        let read = |bytes: &[u8]| read(bytes, all, Mask::new("a", false, false));
        assert!(matches!(read(b"a\0b"), Err(NoText::Binary)));
        assert!(matches!(
            read(&vec![b'a'; (1 << 20) + 2]),
            Err(NoText::Endless)
        ));
        assert!(read(b"a\xffb").unwrap().is_damaged);
    }
}
