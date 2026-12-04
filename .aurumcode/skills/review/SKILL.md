---
name: review
version: 2
paths: ["src/**", "tests/**", "tools/**"]
---
General Rust code review rules of Keyholder MCP.

## REV-001
severity: error
**Errors are handled and carry context.** No `Result` dropped with `let _ =` or `.ok()` without a comment that justifies it. Errors are `error::Error` values with a `Kind`, wrapped with `.context("what was being done")` so callers can still tell the kind (`err.is(Kind::Denied)`), without exposing secrets (see security#sec-002).

## REV-002
severity: error
**New behavior comes with a test.** A behavior change in `src/` brings a test that would fail without it. A fixed bug brings a regression test. Tests do not depend on an external network or a shell; the runner and `exec` tests use the `kh-helper` example as the child process, and the vault tests use the in-process fake in `src/bao/tests.rs`.

## REV-003
**Nothing waits forever.** Every wait on the vault, on a child process or on a socket has a time limit (`reqwest` timeout, `tokio::time::timeout`). Cleanup after a run has its own limit and does not inherit an expired one.

## REV-004
severity: error
**stdout belongs to the MCP protocol.** The server speaks MCP over stdio: nothing in the server may write to stdout except the SDK. No `println!` outside `khcall`, `stash` and `--version`. Logs and the audit trail go to stderr through `clock::log`.

## REV-005
severity: error
**No panic on a request path.** Tool handlers, the runner, the vault client and the inbox return errors instead of calling `unwrap`, `expect`, `panic!` or `unreachable!`, and never `std::process::exit`. The crate denies those lints outside tests; an `#[expect(...)]` needs a reason that holds for every input.

## REV-006
**Windows, Linux and macOS.** No hard-coded `/` paths, `sh`, POSIX signals or system commands in code and tests outside `#[cfg(unix)]`. Use `std::path`, `std::env::split_paths` and `runner::look_path`. What exists on one system only says so in its documentation.

## REV-007
**Messages to the agent are actionable.** Errors returned by tools say what happened and the next step (for example, renew access outside the chat), without internal URLs or HTTP response bodies.

## REV-008
**Formatted and linted code.** Code passes `cargo fmt --check` and `cargo clippy -- -D warnings`. Public items have doc comments. `unsafe` only where the standard library offers no safe call, each block with a `// SAFETY:` comment. English in code, comments and messages.

## REV-009
**Docs follow the change.** A change to an MCP tool, an environment variable or the access flow updates `README.md`, `docs/` and `docs/pt-BR/` in the same PR. A change to an output updates the tutorials' `expected/`.
