//! The way back to the agent.

use std::fmt::Write as _;
use std::io;

use crate::wire::Wire;

/// An answer in one piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The status of HTTP.
    pub status: u16,
    /// JSON, or nothing.
    pub body: Vec<u8>,
    /// Seconds after which it makes sense to ask again.
    pub again_after: Option<u64>,
    /// The name an agent shall give with everything it sends from now on.
    pub session: Option<String>,
}

impl Answer {
    /// Only a status.
    pub const fn empty(status: u16) -> Self {
        let body = Vec::new();
        Self {
            status,
            body,
            again_after: None,
            session: None,
        }
    }

    /// A status and JSON.
    pub const fn json(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            body,
            again_after: None,
            session: None,
        }
    }

    pub(crate) fn send(&self, wire: &Wire) -> io::Result<()> {
        let mut head = start(self.status);
        // Writing into a text cannot fail.
        let _ = write!(head, "Content-Length: {}\r\n", self.body.len());
        if !self.body.is_empty() {
            head.push_str("Content-Type: application/json\r\n");
        }
        if let Some(seconds) = self.again_after {
            let _ = write!(head, "Retry-After: {seconds}\r\n");
        }
        if let Some(session) = &self.session {
            let _ = write!(head, "Mcp-Session-Id: {session}\r\n");
        }
        match self.status {
            401 => head.push_str("WWW-Authenticate: Bearer\r\n"),
            405 => head.push_str("Allow: POST\r\n"),
            _ => {}
        }
        head.push_str("\r\n");
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        wire.write(&bytes)
    }
}

fn start(status: u16) -> String {
    let word = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Error",
    };
    format!("HTTP/1.1 {status} {word}\r\nConnection: close\r\nCache-Control: no-store\r\n")
}

/// The way back to an agent: for an answer in several pieces, and to see whether it still waits.
#[derive(Debug)]
pub struct Line {
    /// `None` once somebody has kept it.
    wire: Option<Wire>,
    is_open: bool,
}

impl Line {
    pub(crate) const fn new(wire: Wire) -> Self {
        let wire = Some(wire);
        Self {
            wire,
            is_open: false,
        }
    }

    pub(crate) fn into_wire(self) -> Option<Wire> {
        self.wire
    }

    /// Takes the way back out of its thread, for an answer that comes much later. The thread ends
    /// then, and the connection stays until what this gives is dropped or the server stops.
    #[must_use]
    pub const fn keep(&mut self) -> Self {
        let wire = self.wire.take();
        Self {
            wire,
            is_open: self.is_open,
        }
    }

    /// Says that nothing more comes.
    pub fn end(&self) {
        if let Some(wire) = &self.wire {
            wire.end();
        }
    }

    /// Sends an event with this JSON. The first one opens the stream; there is no other answer
    /// then.
    pub fn event(&mut self, json: &[u8]) -> io::Result<()> {
        self.send(&[b"data: ", json, b"\n\n"].concat())
    }

    /// Sends something that means nothing, so that nobody on the way takes the quiet for the end.
    pub fn keep_alive(&mut self) -> io::Result<()> {
        self.send(b":\n\n")
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut all = Vec::new();
        if !self.is_open {
            all = start(200).into_bytes();
            all.extend(b"Content-Type: text/event-stream\r\nX-Accel-Buffering: no\r\n\r\n");
            self.is_open = true;
        }
        all.extend(bytes);
        let wire = self.wire.as_ref();
        wire.ok_or(io::ErrorKind::NotConnected)?.write(&all)
    }

    /// Whether the agent has hung up, which takes back what it has asked for.
    pub fn is_gone(&self) -> bool {
        self.wire.as_ref().is_none_or(Wire::is_gone)
    }
}
