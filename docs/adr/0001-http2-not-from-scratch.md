# ADR-0001: HTTP/2 by adopting `h2`, not by hand-rolling

- **Status**: accepted (2026-12-11)
- **Area**: protocol

## Context

http-kit is HTTP/1.1 only. HTTP/2 is a stateful binary framing protocol
with HPACK header compression, flow control, stream multiplexing and
continuation rules: a security-critical surface (historic CVEs cluster
in exactly these state machines). vane carries an in-tree h2 as the
estate reference; the `h2` crate is the ecosystem's battle-tested one.

## Options

1. Hand-roll `http2-kit`: full control, months of work, high risk of
   subtle protocol bugs (fragmentation, padding, CONTINUATION abuse).
2. Adopt `h2` over our transport (`Connection`): frames in/out are plain
   bytes, h2 owns the state machine, http-kit keeps parsing HTTP/1.1.
3. Ignore HTTP/2 until a consumer demands it.

## Decision

Option 2 when a consumer needs it; option 3 until then. http-kit
remains the HTTP/1.1 protocol core, and the estate's HTTP/2 needs route
to the `h2` crate (or vane's in-tree implementation for the proxy). No
`http2-kit` will be written from scratch.

## Consequences

- No new crate to maintain; the h2 crate's security response becomes a
  dependency-management concern (deny/audit already gate it).
- http-kit stays minimal and testable; HTTP/2 features live in the
  consumer that opts in.
