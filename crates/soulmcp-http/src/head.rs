//! What a request says before its body.

use crate::line::Answer;

/// Bytes a head has at most.
pub(crate) const MOST_HEAD: usize = 16 * 1024;
const MOST_HEADERS: usize = 64;

/// How the body comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Framing {
    /// So many bytes.
    Length(usize),
    /// In pieces that each say how long they are.
    Chunked,
}

/// The head of a request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// `POST`, …
    pub method: String,
    /// The path without what follows a `?`.
    pub path: String,
    /// The names in lower case, in the order they came.
    headers: Vec<(String, String)>,
}

impl Head {
    /// Reads a head, up to and with its empty line. What can be understood in two ways is
    /// refused: a proxy in front might understand it in the other one.
    pub fn read(bytes: &[u8]) -> Result<Self, Answer> {
        let wrong = || Answer::empty(400);
        // A line ends with both letters or it is no line.
        let mut before = 0;
        for byte in bytes {
            if *byte == b'\n' && before != b'\r' || before == b'\r' && *byte != b'\n' {
                return Err(wrong());
            }
            before = *byte;
        }
        let mut headers = [httparse::EMPTY_HEADER; MOST_HEADERS];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(bytes) {
            Ok(httparse::Status::Complete(length)) if length == bytes.len() => {}
            Err(httparse::Error::TooManyHeaders) => return Err(Answer::empty(431)),
            _ => return Err(wrong()),
        }
        if request.version != Some(1) {
            return Err(Answer::empty(505));
        }
        let target = request.path.unwrap_or_default();
        let headers = request.headers.iter().map(|header| {
            let value = std::str::from_utf8(header.value).map_err(|_| wrong())?;
            let is_visible = |c: char| c == '\t' || !c.is_control();
            if !value.chars().all(is_visible) {
                return Err(wrong());
            }
            Ok((header.name.to_ascii_lowercase(), value.trim().to_owned()))
        });
        let head = Self {
            method: request.method.unwrap_or_default().to_owned(),
            path: target.split('?').next().unwrap_or_default().to_owned(),
            headers: headers.collect::<Result<_, _>>()?,
        };
        // Names that decide something must not stand there twice.
        let once = [
            "authorization",
            "content-length",
            "host",
            "mcp-method",
            "mcp-name",
            "mcp-protocol-version",
            "origin",
            "transfer-encoding",
        ];
        if once.iter().any(|name| head.all(name).count() > 1) || head.get("host").is_none() {
            return Err(wrong());
        }
        Ok(head)
    }

    /// A header by its name in lower case.
    pub fn get(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        let found = headers.find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }

    /// All headers of this name.
    pub fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a str> {
        let all = self.headers.iter().filter(move |(known, _)| known == name);
        all.map(|(_, value)| value.as_str())
    }

    /// How the body comes.
    pub(crate) fn framing(&self) -> Result<Framing, Answer> {
        match (self.get("content-length"), self.get("transfer-encoding")) {
            (Some(_), Some(_)) => Err(Answer::empty(400)),
            (None, Some(coding)) if coding.eq_ignore_ascii_case("chunked") => Ok(Framing::Chunked),
            (None, Some(_)) => Err(Answer::empty(501)),
            (Some(length), None) => {
                let is_number = !length.is_empty() && length.bytes().all(|b| b.is_ascii_digit());
                let length = length.parse().ok().filter(|_| is_number);
                length.map(Framing::Length).ok_or(Answer::empty(400))
            }
            (None, None) => Ok(Framing::Length(0)),
        }
    }

    /// What `Authorization: Bearer …` holds.
    pub fn bearer(&self) -> Option<&str> {
        let (kind, value) = self.get("authorization")?.split_once(' ')?;
        kind.eq_ignore_ascii_case("bearer").then(|| value.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Head, u16> {
        Head::read(text.as_bytes()).map_err(|answer| answer.status)
    }

    #[test]
    fn a_head_is_read() {
        let head = read(
            "POST /mcp?a=1 HTTP/1.1\r\nHost: a\r\nX-A:  b \r\nAuthorization: bearer k\r\n\r\n",
        );
        let head = head.unwrap();
        assert_eq!((head.method.as_str(), head.path.as_str()), ("POST", "/mcp"));
        assert_eq!((head.get("x-a"), head.bearer()), (Some("b"), Some("k")));
        assert_eq!(head.framing(), Ok(Framing::Length(0)));
    }

    /// Each of them could be two requests, or another one, for a proxy in front.
    #[test]
    fn what_can_be_understood_in_two_ways_is_refused() {
        for headers in [
            "Content-Length: 5\r\nContent-Length: 5",
            "Content-Length: 5\r\nContent-Length: 6",
            "Content-Length: 5\r\nTransfer-Encoding: chunked",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: identity",
            "Transfer-Encoding: chunked, identity",
            "Transfer-Encoding: xchunked",
            "Content-Length: +5",
            "Content-Length: 0x5",
            "Content-Length: 5, 5",
            "Content-Length: ",
            "Content-Length: 99999999999999999999999",
            "Content-Length : 5",
            " Content-Length: 5",
            "X-A: b\r\n Content-Length: 5",
            "X-A: b\nContent-Length: 5",
            "X-A: b\rContent-Length: 5",
            "X-A: b\0",
            "Host: b",
            "Authorization: Bearer a\r\nAuthorization: Bearer b",
        ] {
            let head = read(&format!(
                "POST /mcp HTTP/1.1\r\nHost: a\r\n{headers}\r\n\r\n"
            ));
            let framing = head.and_then(|head| head.framing().map_err(|answer| answer.status));
            assert!(
                matches!(framing, Err(400 | 501)),
                "{headers:?}: {framing:?}"
            );
        }
        assert_eq!(read("POST /mcp HTTP/1.1\r\n\r\n"), Err(400));
        assert_eq!(read("POST /mcp HTTP/1.0\r\nHost: a\r\n\r\n"), Err(505));
        let many = "a: b\r\n".repeat(80);
        assert_eq!(read(&format!("POST / HTTP/1.1\r\n{many}\r\n")), Err(431));
    }
}
