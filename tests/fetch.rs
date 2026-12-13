//! fetch adapter tests under Node: the host's `fetch` is mocked with a JS
//! closure, so no server is needed.
#![cfg(all(target_family = "wasm", feature = "fetch"))]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use http_kit::fetch::{FetchError, fetch};
use http_kit::{Request, Status};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_test::wasm_bindgen_test;

fn request(method: &str, path: &str, query: &str, body: &[u8]) -> Request {
    Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        target: format!("{path}?{query}"),
        headers: BTreeMap::new(),
        body: body.to_vec(),
    }
}

fn install(value: &JsValue) -> JsValue {
    let global = js_sys::global();
    let previous = js_sys::Reflect::get(&global, &JsValue::from_str("fetch")).expect("previous");
    js_sys::Reflect::set(&global, &JsValue::from_str("fetch"), value).expect("install");
    previous
}

fn restore(previous: JsValue) {
    let global = js_sys::global();
    js_sys::Reflect::set(&global, &JsValue::from_str("fetch"), &previous).expect("restore");
}

#[wasm_bindgen_test]
async fn fetch_roundtrip_with_mocked_fetch() {
    let seen_url = Rc::new(RefCell::new(String::new()));
    let seen = Rc::clone(&seen_url);
    let mock = Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |req: JsValue| {
        let url = js_sys::Reflect::get(&req, &JsValue::from_str("url"))
            .unwrap_or_default()
            .as_string()
            .unwrap_or_default();
        *seen.borrow_mut() = url;
        let init = web_sys::ResponseInit::new();
        init.set_status(201);
        let headers = web_sys::Headers::new().expect("headers");
        headers.set("x-mock", "1").expect("set header");
        init.set_headers(&headers);
        let response =
            web_sys::Response::new_with_opt_str_and_init(Some("hello"), &init).expect("response");
        js_sys::Promise::resolve(&response).into()
    });
    let previous = install(mock.as_ref().unchecked_ref());

    let req = request("GET", "/hello", "a=1", b"");
    let result = fetch("http://mock.local", &req).await;

    restore(previous);

    let response = result.expect("fetch ok");
    assert_eq!(seen_url.borrow().as_str(), "http://mock.local/hello?a=1");
    assert_eq!(response.status, Status::Created);
    assert_eq!(response.body, b"hello");
    assert!(
        response
            .headers
            .iter()
            .any(|(k, v)| k == "x-mock" && v == "1"),
        "header must be forwarded: {:?}",
        response.headers
    );
}

#[wasm_bindgen_test]
async fn fetch_without_global_fetch_errors() {
    let previous = install(&JsValue::UNDEFINED);
    let req = request("GET", "/", "", b"");
    let err = fetch("http://mock.local", &req)
        .await
        .expect_err("no fetch available");
    restore(previous);
    assert_eq!(err, FetchError::NoFetch);
}

#[wasm_bindgen_test]
async fn fetch_rejection_surfaces_as_js_error() {
    let mock = Closure::<dyn FnMut(JsValue) -> JsValue>::new(move |_req: JsValue| {
        js_sys::Promise::reject(&JsValue::from_str("network down")).into()
    });
    let previous = install(mock.as_ref().unchecked_ref());
    let req = request("POST", "/submit", "", b"body");
    let err = fetch("http://mock.local", &req)
        .await
        .expect_err("rejected fetch");
    restore(previous);
    assert!(matches!(err, FetchError::Js(_)), "{err:?}");
}
