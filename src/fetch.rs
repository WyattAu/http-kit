//! HTTP client over the platform `fetch` API (browser or Node): http-kit
//! request types in, http-kit response out. No sockets involved, so it
//! works on every wasm target whose host provides `fetch`.
//!
//! The global is looked up dynamically (`globalThis.fetch`) rather than
//! through `window`, so the same code runs in browsers, service workers
//! and Node test harnesses.
#![cfg(target_family = "wasm")]

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::{Request, Response, Status};

/// Why a fetch-based request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The host has no global `fetch` function.
    NoFetch,
    /// A JS call failed (network error, bad URL, rejected promise).
    Js(String),
    /// The JS objects did not have the expected types.
    Malformed,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoFetch => f.write_str("host provides no fetch"),
            Self::Js(e) => write!(f, "fetch: {e}"),
            Self::Malformed => f.write_str("malformed fetch objects"),
        }
    }
}

impl std::error::Error for FetchError {}

fn js_err(value: JsValue) -> FetchError {
    FetchError::Js(
        value
            .as_string()
            .unwrap_or_else(|| format!("{value:?}")),
    )
}

fn lookup_fetch() -> Result<js_sys::Function, FetchError> {
    let global = js_sys::global();
    js_sys::Reflect::get(&global, &JsValue::from_str("fetch"))
        .map_err(js_err)?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| FetchError::NoFetch)
}

/// Performs `request` against `base_url` (e.g. `http://127.0.0.1:8080`)
/// through the host's `fetch`, returning the response with its body
/// already read.
///
/// # Errors
/// Missing `fetch`, rejected promise, or unexpected JS object shapes.
pub async fn fetch(base_url: &str, request: &Request) -> Result<Response, FetchError> {
    let url = if request.query.is_empty() {
        format!("{base_url}{}", request.path)
    } else {
        format!("{base_url}{}?{}", request.path, request.query)
    };
    let init = web_sys::RequestInit::new();
    init.set_method(&request.method);
    let headers = web_sys::Headers::new().map_err(js_err)?;
    for (name, value) in &request.headers {
        headers.append(name, value).map_err(js_err)?;
    }
    init.set_headers(&headers);
    if !request.body.is_empty() {
        let bytes = js_sys::Uint8Array::from(request.body.as_slice());
        init.set_body(&bytes.buffer());
    }
    let js_request = web_sys::Request::new_with_str_and_init(&url, &init).map_err(js_err)?;

    let fetch_fn = lookup_fetch()?;
    let global = js_sys::global();
    let promise: js_sys::Promise = fetch_fn
        .call1(&global, &js_request)
        .map_err(js_err)?
        .dyn_into()
        .map_err(|_| FetchError::Malformed)?;
    let response_value = JsFuture::from(promise).await.map_err(js_err)?;
    let js_response: web_sys::Response = response_value
        .dyn_into()
        .map_err(|_| FetchError::Malformed)?;

    let status = match js_response.status() {
        200 => Status::Ok,
        201 => Status::Created,
        204 => Status::NoContent,
        400 => Status::BadRequest,
        404 => Status::NotFound,
        405 => Status::MethodNotAllowed,
        500 => Status::InternalServerError,
        other => Status::Other(other),
    };
    let mut response = Response::new(status);

    {
        let entries = js_response.headers().entries();
        let iter = js_sys::try_iter(&entries).ok().flatten();
        if let Some(iter) = iter {
            for pair in iter.flatten() {
                let pair: js_sys::Array = match pair.dyn_into() {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                let name = pair.get(0).as_string().unwrap_or_default();
                let value = pair.get(1).as_string().unwrap_or_default();
                if !name.is_empty() {
                    response.headers.push((name, value));
                }
            }
        }
    }

    let text_promise = js_response.text().map_err(js_err)?;
    let text_value = JsFuture::from(text_promise).await.map_err(js_err)?;
    response.body = text_value.as_string().unwrap_or_default().into_bytes();
    Ok(response)
}
