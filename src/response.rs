//! HTTP/1.1 response serialization.

use std::collections::BTreeMap;

/// Status code with its canonical reason phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 200
    Ok,
    /// 201
    Created,
    /// 204
    NoContent,
    /// 400
    BadRequest,
    /// 404
    NotFound,
    /// 405
    MethodNotAllowed,
    /// 408
    RequestTimeout,
    /// 431
    RequestHeaderFieldsTooLarge,
    /// 500
    InternalServerError,
    /// Any other code, passed through.
    Other(u16),
}

impl Status {
    fn code(self) -> u16 {
        match self {
            Self::Ok => 200,
            Self::Created => 201,
            Self::NoContent => 204,
            Self::BadRequest => 400,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::RequestTimeout => 408,
            Self::RequestHeaderFieldsTooLarge => 431,
            Self::InternalServerError => 500,
            Self::Other(c) => c,
        }
    }

    fn reason(self) -> &'static str {
        match self.code() {
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            408 => "Request Timeout",
            431 => "Request Header Fields Too Large",
            500 => "Internal Server Error",
            _ => "Unknown",
        }
    }
}

/// A response ready to be written to the wire. Defaults to
/// `Connection: close`; opt into keep-alive explicitly with
/// [`Response::keep_alive`] (the server loop must then honor it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Status line code.
    pub status: Status,
    /// Header fields in insertion order (names as given).
    pub headers: Vec<(String, String)>,
    /// Body bytes.
    pub body: Vec<u8>,
    /// Whether the connection may be reused after this response.
    pub keep_alive: bool,
}

impl Response {
    /// An empty response with `status`.
    #[must_use]
    pub fn new(status: Status) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            keep_alive: false,
        }
    }

    /// A `text/plain` response.
    #[must_use]
    pub fn text(status: Status, body: impl Into<String>) -> Self {
        let mut r = Self::new(status).body(body.into());
        r.headers
            .push(("content-type".into(), "text/plain; charset=utf-8".into()));
        r
    }

    /// Sets the body.
    #[must_use]
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    /// Adds a header.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Allows the connection to be reused after this response.
    #[must_use]
    pub fn keep_alive(mut self, keep: bool) -> Self {
        self.keep_alive = keep;
        self
    }

    /// Serializes to the wire form (status line, headers, body). A
    /// `Content-Length` is always emitted, overriding any caller value.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 + self.body.len());
        out.extend_from_slice(
            format!(
                "HTTP/1.1 {} {}\r\n",
                self.status.code(),
                self.status.reason()
            )
            .as_bytes(),
        );
        let mut seen: BTreeMap<String, ()> = BTreeMap::new();
        for (name, value) in &self.headers {
            let lower = name.to_ascii_lowercase();
            if lower == "content-length" || lower == "connection" {
                continue;
            }
            if seen.insert(lower, ()).is_some() {
                continue;
            }
            out.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        out.extend_from_slice(format!("content-length: {}\r\n", self.body.len()).as_bytes());
        out.extend_from_slice(if self.keep_alive {
            b"connection: keep-alive\r\n\r\n".as_slice()
        } else {
            b"connection: close\r\n\r\n".as_slice()
        });
        out.extend_from_slice(&self.body);
        out
    }
}

/// Convenience: a 404 response.
#[must_use]
pub fn not_found() -> Response {
    Response::text(Status::NotFound, "not found")
}

/// Convenience: a 405 response.
#[must_use]
pub fn method_not_allowed() -> Response {
    Response::text(Status::MethodNotAllowed, "method not allowed")
}
