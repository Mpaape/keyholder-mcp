# Architecture

Keyholder builds on OpenBao instead of a vault of its own. OpenBao stores and encrypts the secrets, issues short-lived tokens, keeps leases, enforces policies, offers TOTP login and a web UI. Keyholder adds the one missing piece: an MCP server and runner that use a credential **for** the agent without returning it **to** the agent.

## Components

```mermaid
flowchart TB
    subgraph agentside ["Agent side"]
      client["MCP client<br/>(Claude Code, Cursor, Codex)"]
      kh["keyholder-mcp<br/>token in memory only"]
      child["allowed command<br/>(child process)"]
    end
    subgraph vaultside ["Vault side"]
      bao["OpenBao<br/>KV v2, tokens, leases, audit"]
    end
    human["You<br/>(web UI or bao CLI, TOTP)"]
    client -- "stdio: tools, names only" --> kh
    kh -- "HTTP: unwrap, read, list" --> bao
    kh -- "exec, no shell,<br/>clean env" --> child
    child --> ext["API / cloud"]
    human -- "store secrets,<br/>issue wrapped token" --> bao
```

| Component | Origin | Role |
| --- | --- | --- |
| OpenBao | existing ([openbao.org](https://openbao.org)) | Secrets, tokens with TTL, leases, policies, TOTP, web UI, audit |
| `keyholder-mcp` | this project | MCP tools, late binding, masking, allow list, scope; `exec` for a service on the host; `stash` for a value typed by the user |
| `khcall` | this project | Debugging client and tutorial driver |

## Access flow

```mermaid
sequenceDiagram
    actor You
    participant Bao as OpenBao
    participant KH as keyholder-mcp
    participant Agent
    You->>Bao: login (userpass/OIDC + TOTP)
    You->>Bao: token create -ttl -wrap-ttl
    Bao-->>You: wrapped token (single use)
    You->>KH: start with BAO_WRAPPING_TOKEN
    KH->>Bao: unwrap
    Bao-->>KH: client token (kept in memory)
    Agent->>KH: keyholder_run {{vault://...}}
    KH->>Bao: read field
    KH->>KH: exec command, mask output
    KH-->>Agent: masked output
    Note over KH,Bao: TTL ends: reads return 403,<br/>tools say "renew outside the chat"
```

## A secret handed over in the chat

When the user types `/kh <value>` in Claude Code, the value goes around the model, not through it. Details: [Configuration](configuration.md#kh-a-secret-handed-over-in-the-chat); limits: [Security model](security.md#a-secret-typed-in-the-chat-kh).

```mermaid
sequenceDiagram
    actor You
    participant Chat as Claude Code
    participant Hook as stash --hook
    participant KH as keyholder-mcp
    participant Bao as OpenBao
    participant Model
    You->>Chat: /kh value
    Chat->>Hook: UserPromptSubmit, the typed line
    Hook->>KH: the value, over a Unix socket
    KH->>Bao: write to the token's cubbyhole
    KH-->>Hook: kh://id
    Hook-->>Chat: block the prompt
    Chat-->>You: kept as kh://id, not sent to the model
    Note over Chat,Model: the blocked line never reaches the model
    You->>Chat: use kh://id to log in
    Chat->>Model: that prompt, with the reference only
    Model->>KH: keyholder_run {{kh://id}}
    KH->>Bao: read the cubbyhole
    KH->>KH: exec command, mask output
    KH-->>Model: masked output
```

The hook and the server are two processes of the same binary. They find each other through a Unix socket in a directory private to the user, named after the project directory, which Claude Code gives to both its hooks and its MCP servers.

## Modules

One Rust crate. `src/main.rs` is the `keyholder-mcp` binary (the server, `exec` and `stash`) and `src/bin/khcall.rs` is the debugging client.

| Path | Responsibility | Depends on |
| --- | --- | --- |
| `src/main.rs` | Picks the server, `exec`, `stash`, `console` or the askpass helper; reads the configuration; removes the token variables from its own environment | everything below |
| `src/server.rs` | Opens the session, serves the three MCP tools, writes the audit line, wires the runner to the vault | `runner`, `bao`, `inbox`, `config`, `rmcp` |
| `src/runner.rs` | Allow list, placeholder expansion, what the child gets (arguments, environment, files, standard input), exec without shell, environment filter, limits | `refs`, `mask`, `askpass` |
| `src/runner/agent.rs` | An ssh-agent for one run, for `ssh_keys` | `ssh-agent`, `ssh-add` |
| `src/console.rs` | `keyholder-mcp console`: the local page to sign in, keep values, issue sessions and hand a value over; its guards (loopback, launch key and cookie, host, origin, form token) | `bao`, `inbox`, `axum` |
| `src/bao/admin.rs` | What only the console does with the person's token: write and remove values, write the read policy, issue a wrapped session token, sign out | `bao` |
| `src/askpass.rs` | The answers of `askpass`, and the helper ssh, sudo and git run to get them | `serde_json` |
| `src/provider.rs` | Stores outside the vault: runs the operator's command for an `ext://` reference | standard library |
| `src/bao.rs` | OpenBao client: unwrap or log in, KV v2 read, listing, status, dynamic reads and writes with lease revocation, the session's temporary values, clean errors | `refs`, `reqwest` |
| `src/refs.rs` | `vault://path/KEY`, `bao://path?params#field`, `kh://id`, `ext://provider/entry` and `{{...}}` parsing, scope check | `regex` |
| `src/mask.rs` | Replaces known values, and their common encodings, with `[hidden:<ref>]` | `base64` |
| `src/exec.rs` | `keyholder-mcp exec`: a service with secrets in its environment | `bao`, `refs`, `runner` (environment filter) |
| `src/stash.rs` | `keyholder-mcp stash`: recognizes a `/kh` line, answers the prompt hook with a block, reads a value typed in a terminal | `inbox` |
| `src/inbox.rs` | The Unix socket between `stash` and the server: private directory, same-user check, one value in, one reference out | `bao` |
| `src/config.rs` | The `KEYHOLDER_*` variables | `refs`, `runner` |
| `src/clock.rs` | Timestamps, durations and the log line on stderr | standard library |
| `src/error.rs` | One error type with a kind; its message never carries a value | standard library |
| `src/bin/khcall.rs` | Minimal MCP client | `rmcp` |

`runner`, `refs` and `mask` never use `bao`, `reqwest` or the MCP SDK. The runner knows a session only through the `runner::Session` trait; `server`, `exec` and `main` do the wiring, and only `server` gives the runner the vault's session. A new backend (another vault, dynamic cloud credentials) is a new `Session`, not a change to the runner. The code review enforces this direction (`solid#solid-d`, see [Code review](review.md)).

The crate denies `unwrap`, `expect` and `panic!` outside tests, so no request path can panic.

Other code in the repository: `tests/fixtures/kh_helper.rs`, the `kh-helper` example that the runner and `exec` tests start as their child process, and `tools/attribution-guard/`, the maintainer's attribution guard.

## Stack

| Layer | Choice | Why |
| --- | --- | --- |
| Language | Rust, edition 2024; toolchain pinned in `rust-toolchain.toml` | One binary per system, no runtime, no garbage collector; memory safety without one |
| MCP | [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) 3.12 | The official Rust SDK, stdio transport |
| Vault client | OpenBao's HTTP API, called directly with `reqwest` 0.13 over `rustls` | There is no official OpenBao client for Rust. The calls are few: `sys/wrapping/unwrap`, `sys/health`, `sys/seal-status`, KV v2 `data` and `metadata`, `auth/token/lookup-self`, the dynamic path reads, `sys/leases/revoke` and `cubbyhole/keyholder/*` |
| Async runtime | `tokio` | Child processes, timeouts, signals, the Unix socket |
| Execution | `tokio::process::Command` | Argument list, no shell |
| Vault | OpenBao, KV v2 | Open source (MPL-2.0), Linux Foundation |
