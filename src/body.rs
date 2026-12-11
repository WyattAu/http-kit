//! Body framing: how a request's body is delimited, and an incremental
//! decoder so servers can stream bodies instead of buffering them.
//!
//! ```text
//! let kind = BodyKind::ContentLength(5);
//! let mut dec = BodyDecoder::new(kind, 1024);
//! let mut out = Vec::new();
//! dec.feed(b"hel", &mut out)?;   // partial input is fine
//! dec.feed(b"lo", &mut out)?;
//! assert!(dec.is_complete());
//! ```

use crate::request::ParseError;

/// How the body is delimited (after the head).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    /// No body.
    None,
    /// Exactly `n` bytes.
    ContentLength(usize),
    /// `Transfer-Encoding: chunked`.
    Chunked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChunkState {
    SizeLine,
    Data,
    DataCrlf,
    Trailer,
    Done,
}

/// Incremental body decoder: feed raw bytes, get decoded body bytes.
#[derive(Debug)]
pub struct BodyDecoder {
    kind: BodyKind,
    state: ChunkState,
    /// Content-length remaining, or current chunk remaining.
    remaining: usize,
    /// Partial chunk-size/trailer line.
    line: Vec<u8>,
    /// Bytes of the raw stream consumed so far.
    consumed: usize,
    /// Decoded bytes produced so far.
    total: usize,
    /// Cap on decoded bytes.
    max_body: usize,
    complete: bool,
}

impl BodyDecoder {
    /// Creates a decoder for `kind`, rejecting bodies larger than
    /// `max_body`.
    #[must_use]
    pub fn new(kind: BodyKind, max_body: usize) -> Self {
        let (state, remaining, complete) = match kind {
            BodyKind::None => (ChunkState::Done, 0, true),
            BodyKind::ContentLength(n) => (ChunkState::Data, n, n == 0),
            BodyKind::Chunked => (ChunkState::SizeLine, 0, false),
        };
        Self {
            kind,
            state,
            remaining,
            line: Vec::new(),
            consumed: 0,
            total: 0,
            max_body,
            complete,
        }
    }

    /// True once the whole body has been decoded.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Raw bytes consumed so far.
    #[must_use]
    pub fn consumed(&self) -> usize {
        self.consumed
    }

    /// Decoded body bytes so far.
    #[must_use]
    pub fn total(&self) -> usize {
        self.total
    }

    /// Consumes as much of `data` as it can, appending decoded body bytes
    /// to `out`. Returns the number of input bytes consumed.
    ///
    /// # Errors
    /// Malformed chunk framing, or the body cap exceeded.
    pub fn feed(&mut self, data: &[u8], out: &mut Vec<u8>) -> Result<usize, ParseError> {
        if self.complete {
            return Ok(0);
        }
        match self.kind {
            BodyKind::None => {
                self.complete = true;
                Ok(0)
            }
            BodyKind::ContentLength(_) => {
                let n = self.remaining.min(data.len());
                let chunk = data.get(..n).unwrap_or_default();
                self.push(chunk, out)?;
                self.remaining -= n;
                self.consumed += n;
                if self.remaining == 0 {
                    self.complete = true;
                }
                Ok(n)
            }
            BodyKind::Chunked => self.feed_chunked(data, out),
        }
    }

    fn push(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), ParseError> {
        if self.total.saturating_add(bytes.len()) > self.max_body {
            return Err(ParseError::TooLarge);
        }
        self.total += bytes.len();
        out.extend_from_slice(bytes);
        Ok(())
    }

    fn feed_chunked(&mut self, data: &[u8], out: &mut Vec<u8>) -> Result<usize, ParseError> {
        let mut pos = 0usize;
        loop {
            let avail = data.get(pos..).unwrap_or_default();
            match self.state {
                ChunkState::SizeLine => {
                    let Some((line, used)) = take_line(&mut self.line, avail) else {
                        let n = avail.len();
                        pos += n;
                        self.consumed += n;
                        if self.line.len() > 256 {
                            return Err(ParseError::Malformed); // size lines are tiny
                        }
                        return Ok(pos);
                    };
                    pos += used;
                    self.consumed += used;
                    let size_text = line.split(';').next().unwrap_or_default().trim();
                    let size =
                        usize::from_str_radix(size_text, 16).map_err(|_| ParseError::Malformed)?;
                    if size == 0 {
                        self.state = ChunkState::Trailer;
                    } else {
                        self.remaining = size;
                        self.state = ChunkState::Data;
                    }
                }
                ChunkState::Data => {
                    let n = self.remaining.min(avail.len());
                    let chunk = avail.get(..n).unwrap_or_default();
                    self.push(chunk, out)?;
                    self.remaining -= n;
                    pos += n;
                    self.consumed += n;
                    if self.remaining == 0 {
                        self.state = ChunkState::DataCrlf;
                    }
                    if n == 0 {
                        return Ok(pos); // need more input
                    }
                }
                ChunkState::DataCrlf => {
                    // Expect CRLF after chunk data.
                    let mut used = 0;
                    let expect = b"\r\n";
                    for want in expect {
                        match data.get(pos + used) {
                            Some(&got) if got == *want => used += 1,
                            Some(_) => return Err(ParseError::Malformed),
                            None => {
                                pos += used;
                                self.consumed += used;
                                return Ok(pos);
                            }
                        }
                    }
                    pos += used;
                    self.consumed += used;
                    self.state = ChunkState::SizeLine;
                }
                ChunkState::Trailer => {
                    let Some((line, used)) = take_line(&mut self.line, avail) else {
                        let n = avail.len();
                        pos += n;
                        self.consumed += n;
                        if self.line.len() > 8192 {
                            return Err(ParseError::TooLarge);
                        }
                        return Ok(pos);
                    };
                    pos += used;
                    self.consumed += used;
                    if line.is_empty() {
                        self.state = ChunkState::Done;
                        self.complete = true;
                        return Ok(pos);
                    }
                }
                ChunkState::Done => {
                    self.complete = true;
                    return Ok(pos);
                }
            }
        }
    }
}

/// Appends `avail` to `line` until a line ending is seen: returns the
/// complete line (without CRLF) and how many input bytes it used.
/// On `None`, all of `avail` has been buffered: the caller must not
/// re-feed it.
fn take_line(line: &mut Vec<u8>, avail: &[u8]) -> Option<(String, usize)> {
    for (i, &b) in avail.iter().enumerate() {
        if b == b'\n' {
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let text = String::from_utf8_lossy(line).to_string();
            line.clear();
            return Some((text, i + 1));
        }
        line.push(b);
    }
    None
}
