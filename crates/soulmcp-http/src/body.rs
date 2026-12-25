//! Reading a request from a connection, with an end for whoever takes too long.

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use crate::head::{Framing, Head, MOST_HEAD};
use crate::line::Answer;
use crate::wire::Wire;

/// For whoever has typed `http` where it has to be `https`.
const NOT_ENCRYPTED: &[u8] =
    br#"{"error":"This port is encrypted. The address has to begin with https://"}"#;

/// What was read and not yet used, and until when more may come.
pub(crate) struct Incoming<'a> {
    wire: &'a Wire<'a>,
    buffer: Vec<u8>,
    until: Instant,
}

/// Why nothing more comes: with an answer, or without one, since nobody is there.
pub(crate) type End = Option<Answer>;

impl<'a> Incoming<'a> {
    pub(crate) fn new(wire: &'a Wire<'a>, time: Duration) -> Self {
        Self {
            wire,
            buffer: Vec::new(),
            until: Instant::now() + time,
        }
    }

    /// Reads more, which can be nothing at all if the connection is encrypted.
    fn more(&mut self) -> Result<(), End> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Some(Answer::empty(408)));
        }
        let tcp = self.wire.tcp();
        tcp.set_read_timeout(Some(left)).map_err(|_| None)?;
        let mut piece = [0; 4096];
        match self.wire.read(&mut piece) {
            Ok(None) => Ok(()),
            Ok(Some(0)) => Err(None),
            Ok(Some(count)) => {
                self.buffer.extend(piece.iter().take(count));
                Ok(())
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => Ok(()),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Err(Some(Answer::empty(408)))
            }
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                Err(Some(Answer::json(400, NOT_ENCRYPTED.to_vec())))
            }
            Err(_) => Err(None),
        }
    }

    pub(crate) fn head(&mut self) -> Result<Head, End> {
        const END: &[u8] = b"\r\n\r\n";
        let mut looked = 0;
        loop {
            let rest = self.buffer.get(looked..).unwrap_or_default();
            if let Some(at) = rest.windows(END.len()).position(|four| four == END) {
                let head: Vec<u8> = self.buffer.drain(..looked + at + END.len()).collect();
                return Head::read(&head).map_err(Some);
            }
            looked = self.buffer.len().saturating_sub(END.len() - 1);
            if self.buffer.len() >= MOST_HEAD {
                return Err(Some(Answer::empty(431)));
            }
            self.more()?;
        }
    }

    pub(crate) fn body(
        &mut self,
        head: &Head,
        most: usize,
        time: Duration,
    ) -> Result<Vec<u8>, End> {
        let framing = head.framing().map_err(Some)?;
        self.until = Instant::now() + time;
        if matches!(framing, Framing::Length(length) if length > most) {
            return Err(Some(Answer::empty(413)));
        }
        let asks = head.get("expect");
        if asks.is_some_and(|asks| asks.eq_ignore_ascii_case("100-continue")) {
            let go_on = b"HTTP/1.1 100 Continue\r\n\r\n";
            self.wire.write(go_on).map_err(|_| None)?;
        }
        match framing {
            Framing::Length(length) => self.take(length),
            Framing::Chunked => self.pieces(most),
        }
    }

    fn take(&mut self, length: usize) -> Result<Vec<u8>, End> {
        while self.buffer.len() < length {
            self.more()?;
        }
        Ok(self.buffer.drain(..length).collect())
    }

    /// A line without its end.
    fn line(&mut self) -> Result<Vec<u8>, End> {
        /// Longer than any number, with room for what may stand behind it.
        const MOST_LINE: usize = 256;
        loop {
            if let Some(at) = self.buffer.iter().position(|byte| *byte == b'\n') {
                let mut line = self.take(at + 1)?;
                line.pop();
                if line.pop() != Some(b'\r') || line.contains(&b'\r') {
                    return Err(Some(Answer::empty(400)));
                }
                return Ok(line);
            }
            if self.buffer.len() > MOST_LINE {
                return Err(Some(Answer::empty(400)));
            }
            self.more()?;
        }
    }

    fn pieces(&mut self, most: usize) -> Result<Vec<u8>, End> {
        let wrong = || Some(Answer::empty(400));
        let mut body = Vec::new();
        loop {
            let line = self.line()?;
            let digits = line.split(|byte| *byte == b';').next().unwrap_or_default();
            let digits = std::str::from_utf8(digits).map_err(|_| wrong())?;
            let is_number = (1..=8).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
            let length = usize::from_str_radix(digits, 16).ok().filter(|_| is_number);
            let length = length.ok_or_else(wrong)?;
            if length == 0 {
                break;
            }
            if body.len() + length > most {
                return Err(Some(Answer::empty(413)));
            }
            body.append(&mut self.take(length)?);
            if self.take(2)? != b"\r\n" {
                return Err(wrong());
            }
        }
        // What stands behind the last piece says nothing we would ask for.
        if !self.line()?.is_empty() {
            return Err(wrong());
        }
        Ok(body)
    }

    /// Reads what nobody wants, up to so many bytes.
    pub(crate) fn skip(&mut self, most: usize) {
        let mut skipped = 0;
        while skipped < most && self.more().is_ok() {
            skipped += self.buffer.len();
            self.buffer.clear();
        }
    }
}
