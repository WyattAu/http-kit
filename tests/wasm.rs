//! Protocol-core runtime tests on wasm (Node via wasm-bindgen-test):
//! parsing, routing and body streaming really run there, not just compile.
#![cfg(target_family = "wasm")]

use http_kit::body::{BodyDecoder, BodyKind};
use http_kit::request::{Limits, parse};
use http_kit::router::PathParams;
use http_kit::{Request, Response, Router, Status};
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn parses_a_request_on_wasm() {
    let raw = b"GET /hello?name=wyatt HTTP/1.1\r\nHost: example.com\r\n\r\n";
    let (req, consumed) = parse(raw, Limits::default())
        .expect("parse ok")
        .expect("complete request");
    assert_eq!(consumed, raw.len());
    assert_eq!(req.path, "/hello");
    assert_eq!(req.query, "name=wyatt");
    assert_eq!(req.header("host"), Some("example.com"));
}

#[wasm_bindgen_test]
fn routes_with_path_params_on_wasm() {
    let router = Router::new().route(
        "GET",
        "/items/{id}",
        |_r: &Request, p: &PathParams| {
            Response::text(Status::Ok, p.get("id").map(String::as_str).unwrap_or("?"))
        },
    );
    let req = Request {
        method: "GET".into(),
        path: "/items/42".into(),
        query: String::new(),
        target: "/items/42".into(),
        headers: Default::default(),
        body: Vec::new(),
    };
    let resp = router.dispatch(&req);
    assert_eq!(resp.status, Status::Ok);
    assert_eq!(resp.body, b"42");
}

#[wasm_bindgen_test]
fn streams_a_chunked_body_on_wasm() {
    let mut dec = BodyDecoder::new(BodyKind::Chunked, 1024);
    let mut out = Vec::new();
    for part in [&b"5\r\nhel"[..], b"lo\r\n", b"0\r\n", b"\r\n"] {
        dec.feed(part, &mut out).expect("feed");
    }
    assert!(dec.is_complete());
    assert_eq!(out, b"hello");
}
