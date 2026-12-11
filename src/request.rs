//! HTTP/1.1 request parsing: incremental (returns `None` while the
//! buffer is incomplete), allocation-lean, and transport-free.
//!
//! ```text
//! GET /hello?name=wyatt HTTP/1.1\r\nHost: x\r\n\r\n
//! ```

use std::collections::BTreeMap;

use crate::body::{BodyDecoder, BodyKind};
use std::fmt;

/// Why a request could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The request line or a header line is malformed.
    Malformed,
    /// A header value is not valid UTF-8 / contains invalid bytes.
    InvalidHeader,
    /// `Content-Length` is not a number or over the configured cap.
    BadContentLength,
    /// The request is larger than the configured limits.
    TooLarge,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed request"),
            Self::InvalidHeader => f.write_str("invalid header"),
            Self::BadContentLength => f.write_str("bad content-length"),
            Self::TooLarge => f.write_str("request too large"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Limits applied while parsing (checked as data arrives, so an
/// attacker cannot grow the buffer unboundedly before rejection).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Maximum bytes of request line + headers.
    pub max_head: usize,
    /// Maximum body bytes.
    pub max_body: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_head: 8 * 1024,
            max_body: 1024 * 1024,
        }
    }
}

/// A parsed HTTP/1.1 request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Method token, uppercased as sent (`GET`, `POST`, ...).
    pub method: String,
    /// Path portion of the request target (`/hello`).
    pub path: String,
    /// Query string without the `?` (`name=wyatt`), empty when absent.
    pub query: String,
    /// Request target exactly as sent (origin-form), for logging.
    pub target: String,
    /// Header fields, lowercased names, first occurrence wins.
    pub headers: BTreeMap<String, String>,
    /// Body bytes (the `Content-Length` prefix, or empty).
    pub body: Vec<u8>,
}

impl Request {
    /// First value for `name` (lowercased), if present.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

/// Parses one request from `buf`.
///
/// Returns `Ok(None)` when `buf` does not yet contain a full request
/// (call again with more bytes), `Ok(Some((request, consumed)))` when it
/// does, or a [`ParseError`]. Only the first request in the buffer is
/// parsed; pipelined requests are the caller's loop.
///
/// # Errors
/// Malformed request line/headers, invalid content length, or limits.
pub fn parse(buf: &[u8], limits: Limits) -> Result<Option<(Request, usize)>, ParseError> {
    let Some(head) = parse_head(buf, limits)? else {
        return Ok(None);
    };
    let mut decoder = BodyDecoder::new(head.body, limits.max_body);
    let mut body = Vec::new();
    decoder.feed(buf.get(head.head_len..).unwrap_or_default(), &mut body)?;
    if !decoder.is_complete() {
        return Ok(None);
    }
    let mut request = head.request;
    request.body = body;
    Ok(Some((request, head.head_len + decoder.consumed())))
}

/// A parsed request head: the request line + headers, the body framing, and
/// where the body starts. Use [`BodyDecoder`] to stream the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// Request line + headers (body empty).
    pub request: Request,
    /// How the body is delimited.
    pub body: BodyKind,
    /// Length of the head (through the final CRLFCRLF).
    pub head_len: usize,
}

/// Parses just the head of a request.
///
/// Returns `Ok(None)` when `buf` does not yet contain the full head.
///
/// # Errors
/// Malformed request line/headers, invalid content length, or limits.
pub fn parse_head(buf: &[u8], limits: Limits) -> Result<Option<Head>, ParseError> {
    let Some(head_end) = find_head_end(buf) else {
        if buf.len() > limits.max_head {
            return Err(ParseError::TooLarge);
        }
        return Ok(None);
    };
    if head_end > limits.max_head {
        return Err(ParseError::TooLarge);
    }
    let head = std::str::from_utf8(buf.get(..head_end).unwrap_or_default())
        .map_err(|_| ParseError::InvalidHeader)?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or(ParseError::Malformed)?;
    let mut parts = request_line.split(' ');
    let method = parts.next().ok_or(ParseError::Malformed)?;
    let target = parts.next().ok_or(ParseError::Malformed)?;
    let version = parts.next().ok_or(ParseError::Malformed)?;
    if !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return Err(ParseError::Malformed);
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(ParseError::Malformed)?;
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Err(ParseError::Malformed);
        }
        headers
            .entry(name)
            .or_insert_with(|| value.trim().to_string());
    }
    let chunked = headers
        .get("transfer-encoding")
        .map(|v| v.eq_ignore_ascii_case("chunked"))
        .unwrap_or(false);
    if chunked && headers.contains_key("content-length") {
        // Request smuggling defense: both framings in one message.
        return Err(ParseError::Malformed);
    }
    let body = if chunked {
        BodyKind::Chunked
    } else {
        match headers.get("content-length") {
            Some(v) => {
                let n = v
                    .parse::<usize>()
                    .map_err(|_| ParseError::BadContentLength)?;
                if n > limits.max_body {
                    return Err(ParseError::TooLarge);
                }
                BodyKind::ContentLength(n)
            }
            None => BodyKind::None,
        }
    };
    Ok(Some(Head {
        request: Request {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            target: target.to_string(),
            headers,
            body: Vec::new(),
        },
        body,
        head_len: head_end + 4,
    }))
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}
