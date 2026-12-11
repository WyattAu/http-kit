//! Protocol-level tests: parsing byte streams (including every
//! incomplete/oversized edge), response wire format, and routing.

use http_kit::request::{parse, Limits, ParseError};
use http_kit::response::{Response, Status};
use http_kit::router::PathParams;
use http_kit::{Request, Router};

fn limits() -> Limits {
    Limits::default()
}

#[test]
fn parses_simple_get() {
    let raw = b"GET /hello?name=wyatt HTTP/1.1\r\nHost: example.com\r\naccept: text/plain\r\n\r\n";
    let (req, consumed) = parse(raw, limits())
        .expect("parse ok")
        .expect("complete request");
    assert_eq!(consumed, raw.len());
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/hello");
    assert_eq!(req.query, "name=wyatt");
    assert_eq!(req.header("host"), Some("example.com"));
    assert_eq!(req.header("accept"), Some("text/plain"));
    assert!(req.body.is_empty());
}

#[test]
fn incomplete_returns_none_then_completes() {
    let raw = b"POST /submit HTTP/1.1\r\ncontent-length: 5\r\n\r\nhello";
    // Cut anywhere before the full body + once mid-headers.
    for cut in [1, 10, 30, raw.len() - 1] {
        assert_eq!(
            parse(raw.get(..cut).expect("cut within"), limits()),
            Ok(None),
            "cut at {cut} must be incomplete"
        );
    }
    let (req, consumed) = parse(raw, limits())
        .expect("parse ok")
        .expect("complete request");
    assert_eq!(consumed, raw.len());
    assert_eq!(req.method, "POST");
    assert_eq!(req.body, b"hello");
}

#[test]
fn pipelined_requests_consume_one_at_a_time() {
    let raw = b"GET /a HTTP/1.1\r\n\r\nGET /b HTTP/1.1\r\n\r\n";
    let (first, consumed) = parse(raw, limits()).expect("ok").expect("first");
    assert_eq!(first.path, "/a");
    let (second, _) = parse(raw.get(consumed..).expect("rest"), limits())
        .expect("ok")
        .expect("second");
    assert_eq!(second.path, "/b");
}

#[test]
fn rejects_malformed_head() {
    assert_eq!(
        parse(b"GARBAGE\r\n\r\n", limits()),
        Err(ParseError::Malformed)
    );
    assert_eq!(
        parse(b"GET / HTTP/2.0\r\n\r\n", limits()),
        Err(ParseError::Malformed)
    );
    assert_eq!(
        parse(b"GET / HTTP/1.1\r\nbad-header-line\r\n\r\n", limits()),
        Err(ParseError::Malformed)
    );
}

#[test]
fn rejects_bad_and_oversized_content_length() {
    assert_eq!(
        parse(b"POST / HTTP/1.1\r\ncontent-length: nope\r\n\r\n", limits()),
        Err(ParseError::BadContentLength)
    );
    let big = Limits {
        max_body: 8,
        ..Limits::default()
    };
    assert_eq!(
        parse(b"POST / HTTP/1.1\r\ncontent-length: 9\r\n\r\n", big),
        Err(ParseError::TooLarge)
    );
}

#[test]
fn rejects_oversized_head() {
    let tiny = Limits {
        max_head: 16,
        ..Limits::default()
    };
    assert_eq!(
        parse(
            b"GET /very/long/path/that/exceeds/limits HTTP/1.1\r\n",
            tiny
        ),
        Err(ParseError::TooLarge)
    );
}

#[test]
fn response_wire_format_is_canonical() {
    let r = Response::text(Status::Ok, "hi")
        .header("x-req", "1")
        .header("Content-Length", "999") // caller value must lose
        .header("x-req", "2"); // duplicate must be dropped
    assert_eq!(
        r.to_bytes(),
        b"HTTP/1.1 200 OK\r\ncontent-type: text/plain; charset=utf-8\r\nx-req: 1\r\ncontent-length: 2\r\nconnection: close\r\n\r\nhi".to_vec()
    );
}

#[test]
fn router_dispatches_and_distinguishes_404_405() {
    let router = Router::new()
        .route("GET", "/items", |_r: &Request, _p: &PathParams| {
            Response::text(Status::Ok, "list")
        })
        .route("POST", "/items", |_r: &Request, _p: &PathParams| {
            Response::new(Status::Created)
        });

    let get = Request {
        method: "GET".into(),
        path: "/items".into(),
        query: String::new(),
        target: "/items".into(),
        headers: Default::default(),
        body: Vec::new(),
    };
    assert_eq!(router.dispatch(&get).status, Status::Ok);

    let post = Request {
        method: "POST".into(),
        ..get.clone()
    };
    assert_eq!(router.dispatch(&post).status, Status::Created);

    let delete = Request {
        method: "DELETE".into(),
        ..get.clone()
    };
    assert_eq!(router.dispatch(&delete).status, Status::MethodNotAllowed);

    let missing = Request {
        path: "/nope".into(),
        target: "/nope".into(),
        ..get
    };
    assert_eq!(router.dispatch(&missing).status, Status::NotFound);
}

#[test]
fn keep_alive_is_explicit() {
    let close = Response::new(Status::Ok);
    assert!(close
        .to_bytes()
        .windows(17)
        .any(|w| w == b"connection: close"));
    let keep = Response::new(Status::Ok).keep_alive(true);
    assert!(keep
        .to_bytes()
        .windows(22)
        .any(|w| w == b"connection: keep-alive"));
}

#[test]
fn parses_chunked_body() {
    let raw = b"POST /upload HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\nx-trailer: 1\r\n\r\n";
    let (req, consumed) = parse(raw, limits()).expect("ok").expect("complete");
    assert_eq!(consumed, raw.len());
    assert_eq!(req.body, b"hello world");
    assert_eq!(req.method, "POST");
}

#[test]
fn chunked_is_incremental() {
    let raw = b"POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
    for cut in [20, 40, 60, raw.len() - 1] {
        assert_eq!(
            parse(raw.get(..cut).expect("cut"), limits()),
            Ok(None),
            "cut at {cut}"
        );
    }
    assert!(parse(raw, limits()).expect("ok").is_some());
}

#[test]
fn chunked_rejects_smuggling_and_oversize() {
    // Both framings in one message: rejected (request smuggling).
    assert_eq!(
        parse(
            b"POST / HTTP/1.1\r\ncontent-length: 5\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n",
            limits()
        ),
        Err(ParseError::Malformed)
    );
    // Body cap enforced across chunks.
    let small = Limits {
        max_body: 8,
        ..Limits::default()
    };
    assert_eq!(
        parse(
            b"POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n5\r\nworld\r\n0\r\n\r\n",
            small
        ),
        Err(ParseError::TooLarge)
    );
    // Bad hex size.
    assert_eq!(
        parse(
            b"POST / HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\nzz\r\n",
            limits()
        ),
        Err(ParseError::Malformed)
    );
}

#[test]
fn router_captures_path_params() {
    let router = Router::new().route(
        "GET",
        "/items/{id}/detail",
        |_r: &Request, p: &PathParams| {
            Response::text(
                Status::Ok,
                p.get("id").map(String::as_str).unwrap_or("missing"),
            )
        },
    );
    let req = Request {
        method: "GET".into(),
        path: "/items/42/detail".into(),
        query: String::new(),
        target: "/items/42/detail".into(),
        headers: Default::default(),
        body: Vec::new(),
    };
    let resp = router.dispatch(&req);
    assert_eq!(resp.body, b"42");
    assert_eq!(resp.status, Status::Ok);

    // Pattern matches but method does not: 405.
    let req_post = Request {
        method: "POST".into(),
        ..req.clone()
    };
    assert_eq!(router.dispatch(&req_post).status, Status::MethodNotAllowed);

    // Segment count differs: 404 (not a path match).
    let req_missing = Request {
        path: "/items/42".into(),
        target: "/items/42".into(),
        ..req
    };
    assert_eq!(router.dispatch(&req_missing).status, Status::NotFound);
}

#[test]
fn body_decoder_streams_content_length() {
    use http_kit::body::BodyKind;
    use http_kit::BodyDecoder;
    let mut dec = BodyDecoder::new(BodyKind::ContentLength(5), 8);
    let mut out = Vec::new();
    assert_eq!(dec.feed(b"hel", &mut out).expect("feed"), 3);
    assert!(!dec.is_complete());
    assert_eq!(dec.feed(b"lo world", &mut out).expect("feed"), 2);
    assert!(dec.is_complete());
    assert_eq!(out, b"hello");
    assert_eq!(dec.consumed(), 5);
    assert_eq!(dec.total(), 5);
}

#[test]
fn body_decoder_streams_chunked_across_feeds() {
    use http_kit::body::BodyKind;
    use http_kit::BodyDecoder;
    let mut dec = BodyDecoder::new(BodyKind::Chunked, 1024);
    let mut out = Vec::new();
    for part in [&b"5\r\nhel"[..], b"lo\r\n", b"0\r\n", b"\r\n"] {
        dec.feed(part, &mut out).expect("feed");
    }
    assert!(dec.is_complete());
    assert_eq!(out, b"hello");
}

#[test]
fn body_decoder_enforces_cap_across_feeds() {
    use http_kit::body::BodyKind;
    use http_kit::BodyDecoder;
    let mut dec = BodyDecoder::new(BodyKind::Chunked, 4);
    let mut out = Vec::new();
    assert_eq!(
        dec.feed(b"5\r\nhello\r\n", &mut out),
        Err(ParseError::TooLarge)
    );
}

#[test]
fn parse_head_separates_body() {
    use http_kit::{parse_head, BodyKind};
    let raw = b"POST /x HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
    let head = parse_head(raw, limits()).expect("ok").expect("head");
    assert_eq!(head.body, BodyKind::Chunked);
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("head terminator")
        + 4;
    assert_eq!(head.head_len, head_end);
    assert!(head.request.body.is_empty());
    assert_eq!(head.request.path, "/x");

    // Partial head: no complete header block yet.
    assert_eq!(
        parse_head(b"POST /x HTTP/1.1\r\nHost: t\r\n", limits()),
        Ok(None)
    );
}
