---
name: solid
version: 2
paths: ["src/**"]
---
SOLID principles applied to this project's Rust code. In Rust, "class" becomes module and type, and "inheritance" becomes composition and traits.

## SOLID-S
**One responsibility per module.** Each module has one reason to change: `refs` parses references, `mask` hides values, `runner` executes, `bao` talks to OpenBao, `inbox` carries a typed value to the session, `server` wires everything to MCP. Vault logic in the runner, or execution logic in `bao`, is a finding. Functions with more than one clear responsibility should be split.

## SOLID-O
**Open for extension, closed for modification.** New secret backends or adapters (AWS, GCP, SSH) come in as new `runner::Session` implementations or a new module, without changing the core flow of `Runner::run`. A `match` on backend type inside the runner is a finding.

## SOLID-L
**Substitution without surprise.** Every `runner::Session` and `refs::Resolver` honors the same contract: it returns the value or an error without the value, finishes in bounded time, and has no side effect the agent can see. A test fake and `bao::Run` must be interchangeable.

## SOLID-I
**Small traits, defined by the consumer.** Traits are declared in the module that uses them (like `runner::Session`), with the smallest set of methods needed. No traits "just in case" and no large traits exported by the producer.

## SOLID-D
severity: error
**Depend on abstractions.** `runner`, `refs` and `mask` do not use `crate::bao`, `reqwest` or the MCP SDK (`rmcp`). Concrete dependencies are wired only in `server`, `exec` and `main`. A `use` that inverts this direction blocks the merge.
