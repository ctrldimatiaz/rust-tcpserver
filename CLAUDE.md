# Project: Redis-like TCP Server + Client

## Overview
A Cargo workspace containing an async TCP server implementing a Redis-like
key-value protocol, and a client crate for exercising it. This file gives
Claude Code the context it needs to work on this repo consistently across
sessions — keep it updated as the project evolves.

## Workspace layout

```
.
├── Cargo.toml          # workspace root
├── server/             # the TCP server (async, tokio-based)
│   └── src/
│       └── network/        # network related
│               handler.rs      # responsible for handling incoming messages (parse, store and return response)
│               listener.rs     # responsible for actively listening for incoming messages
│       └── storage/        # storage related 
│               store.rs        # responsible for managing the storage of key value pairs
├── client/             # the client crate/binary
│   └── src/
└── protocol/           # wire protocol + command definitions
│   └── src/
│           parser.rs   # command parser functionality
│           command.rs  # available commands
│           errors.rs   # common errors on protocol
```

## Tech stack & conventions
- Rust edition: 2026
- Async runtime: tokio (confirm version, and which features are enabled —
  `io`, `net`)
- Error handling: log
- Logging: log+env_logger
- Style: run `cargo fmt` before considering any task done; no `unwrap()`/
  `expect()` in server request-handling paths — propagate errors instead.
- Concurrency model: one task per connection and shared state via
  `Arc<Mutex<...>>` 

## Protocol / commands supported

- Command: GET, SET, DEL
- Wire format: UTF-8
- Max message size / framing approach: No size limit. Reads until encountering \n

- All the protocol are parsed with lib protocol parse_commands function at parser.rs  

## Current state
- Server: initial implementation in place — accepts connections, handles
  basic commands. **No unit or integration tests yet.**
- Server: initial implementation of message handling has no cap on the message received. **There must be a cap in order to prevent blocking of read_line function**
- Client: initial implementation in place. **Needs configurable
  parameters** (timeout, concurrency level, command to execute) so it can be used
  to drive async load/integration tests against the server.
- Not yet handled: [graceful shutdown]

## Testing goals (near-term focus)
1. Unit tests for command parsing/serialization in isolation (no socket
   I/O) — fast, deterministic, run on every change.
2. Integration tests that spin up the server on an ephemeral port
   (`127.0.0.1:0`), connect one or more clients, and assert on
   request/response behavior — use `#[tokio::test]`.
3. Client parameters needed for testability:
   - connection timeout
   - number of concurrent connections (to test the server under
     concurrent load)
4. Concurrency correctness: tests that open multiple clients
   simultaneously and assert no data races / lost updates on shared state.

## Commands Claude should run to verify its own work

```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

## Ground rules for Claude Code in this repo

- Always run the verification commands above before declaring a task done;
  report any failures rather than silently working around them.
- Prefer small, reviewable diffs — one concern per change (e.g. "add SET
  unit tests" as its own step, not bundled with unrelated refactors).
- When adding client parameters, keep backward-compatible defaults so
  existing manual usage doesn't break.
- Ask before adding new dependencies; note the reason for each one added.
- Do not change the wire protocol without flagging it explicitly — tests
  and both crates depend on it staying in sync.
