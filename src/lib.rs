//! # estate-http-kit
//!
//! The estate HTTP protocol core: incremental HTTP/1.1 request parsing,
//! response serialization, and a runtime-agnostic router. No IO, no
//! runtime, no unsafe. The IO half lives elsewhere by design:
//! `uring-http-kit` for the io_uring path, `executor-kit` (`exec-driver`)
//! once listener support lands, or any other transport the caller brings.
//!
//! ```no_run
//! use http_kit::{Request, Response, Router, Status};
//!
//! let router = Router::new().route(
//!     "GET",
//!     "/hello/{name}",
//!     |_req: &Request, params: &http_kit::router::PathParams| {
//!         Response::text(Status::Ok, format!("hello {}", params.get("name").map(String::as_str).unwrap_or("?")))
//!     },
//! );
//! ```
//!
//! Position (ADR-0002): this is NOT an axum replacement. axum's gravity is
//! the tower/hyper ecosystem; estate-http-kit is the estate's own protocol layer
//! for services that already run on estate transports.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod body;
#[cfg(all(feature = "fetch", target_family = "wasm"))]
pub mod fetch;
pub mod request;
pub mod response;
pub mod router;

pub use body::{BodyDecoder, BodyKind};
pub use request::{parse, parse_head, Head, Limits, ParseError, Request};
pub use response::{Response, Status};
pub use router::Router;
