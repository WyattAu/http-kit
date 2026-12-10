# AGENTS.md — http-kit

<!-- gen-agents-md v1 managed: begin (regenerate with scripts/gen-agents-md.py) -->
Generated 2026-12-10 from engineering-standards/estate.yml.

**What this is**: estate HTTP/1.1 protocol core + runtime-agnostic router.

| Registry | |
|---|---|
| area | conc |
| status | draft |
| crates.io | unpublished (publish gate pending) |
| site | n/a |
| docs tier | k |

**Canon**: validation ladder and invariants live in engineering-standards/
AGENTS.md; fleet rules in ~/.config/opencode/instructions/; key pattern
in the estate-keys skill. Dogfood before writing: `gh search code --owner WyattAu`.
<!-- gen-agents-md v1 managed: end -->

<!-- hand-authored: preserved on regeneration -->
## Hard rules

- No IO and no runtime in this crate: transports are separate crates by design.
- Parsing is incremental: never buffer past the request that was asked for; never
  assume the whole request is in one read.
- `unsafe` is forbidden; unwrap/panic/indexing are denied (Tier-A-style lints).

## Known traps

- The head-end scan is `\r\n\r\n`; a lone `\n\n` is malformed input, not a shortcut.
- `content-length` must be validated before body slicing, and capped before
  allocation (limits are checked as data arrives).
<!-- end hand-authored -->
