# http-kit

The estate HTTP protocol core: incremental HTTP/1.1 request parsing,
response serialization, and a runtime-agnostic router. Zero dependencies,
no IO, no runtime, no unsafe.

Position: this is **not** an axum replacement (axum's gravity is the
tower/hyper ecosystem). http-kit is the protocol layer for estate services
that already run on estate transports: `uring-http-kit` for the io_uring
path, `executor-kit` once its listener support lands, or anything else the
caller brings. The modularity is the point: protocol here, transport
there, router in between.

## What it does

| Module | Responsibility |
|---|---|
| `request` | Incremental HTTP/1.1 parsing: `parse(buf, limits) -> Ok(None)` while incomplete, `Ok(Some((req, consumed)))` when complete, typed errors for malformed/oversized input. Pipelining-friendly. |
| `response` | `Response` + canonical serialization (always emits `content-length`, `connection: close` in v0.1, drops caller duplicates). |
| `router` | Method + exact-path dispatch with 404 vs 405 distinction. Handlers are plain `Fn(&Request) -> Response`: composes with any runtime. |

## Quick start

```rust
use http_kit::{Request, Response, Router, Status};

let router = Router::new()
    .route("GET", "/hello", |_req: &Request| Response::text(Status::Ok, "hello"));

let req = Request {
    method: "GET".into(),
    path: "/hello".into(),
    query: String::new(),
    target: "/hello".into(),
    headers: Default::default(),
    body: Vec::new(),
};
let resp = router.dispatch(&req);
assert_eq!(resp.status, Status::Ok);
```

## wasm

Compiles and is fully usable on `wasm32-unknown-unknown`: zero
dependencies, no IO, no threads. Verified 2026-12-11 (see
executor-kit/docs/wasm.md for the estate-wide matrix).

## Running for real

`examples/server.rs` serves HTTP on executor-kit's io_uring driver
(published `exec-core`/`exec-driver` 0.1.0):

```sh
cargo run --example server   # then: curl http://127.0.0.1:8080/hello/wyatt
```

## Status

v0.1.0: protocol core complete for HTTP/1.1 request/response and routing.
Roadmap: keep-alive, chunked transfer-encoding, path params, HTTP/2
(separate crate), body streaming. See PLAN.md.
