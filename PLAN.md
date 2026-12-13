# PLAN — http-kit ledger

| ID | Milestone | Status | Evidence |
|---|---|---|---|
| H0 | Protocol core: incremental parse, canonical response, router | done | v0.1.0: tests/protocol.rs covers incomplete/oversized/pipelined input, wire format, 404/405 |
| H1 | Keep-alive + chunked | done | Response::keep_alive(bool) (default close); chunked request bodies parsed incrementally with trailer support, body cap across chunks, and both-framings rejection (smuggling defense) |
| H2 | Path params (`/items/{id}`) + extractors | todo | axum-adjacent ergonomics without tower |
| H3 | Body streaming | done | BodyDecoder state machine (content-length + chunked across arbitrary feeds, cap enforced across feeds) and parse_head; parse() is now built on them (behavior unchanged, 17 protocol tests) |
| H4 | HTTP/2 | decided | ADR-0001: adopt the `h2` crate over our Connection when a consumer needs it; never hand-roll the state machine |
| H5 | Consumer wiring | done | examples/server.rs + tests/server.rs run HTTP over exec-driver's io_uring listener (dogfoods published exec-core/exec-driver 0.1.0): GET with path param and POST body roundtrip, end to end |
| H7 | fetch client adapter (`fetch` feature) | done | http-kit Request -> platform fetch -> http-kit Response on wasm (browser/Node); 3 runtime tests under Node with a mocked fetch |
| H6 | Publish gates | todo | after a consumer pins it (`estate-http-kit` on crates.io) |

## Resume block

Next action: keep-alive framing (H1) or consumer wiring (H5) once executor accept lands.
