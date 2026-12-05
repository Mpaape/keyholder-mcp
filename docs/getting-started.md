# Getting started

This page takes you from zero to an agent calling an API with a credential it never sees. Each step links to the reference or tutorial that explains it in depth.

## The short way

```bash
keyholder-mcp setup                    # once: a vault of your own on this machine, registered in Claude Code and Codex
keyholder-mcp set OPENAI_API_KEY       # asks the value without showing it
```

Restart Claude Code and ask the agent. `setup` installs OpenBao by itself on Linux, macOS and Windows, the vault unseals itself after a restart, and `keyholder-mcp update` keeps Keyholder and OpenBao current. The [personal vault tutorial](tutorials/personal.md) shows each step. The rest of this page sets up a vault by hand: for a team, a server or a vault you already run.

## 1. Requirements

| Tool | Version | Why |
| --- | --- | --- |
| [Rust](https://rustup.rs), through rustup, and a C compiler | toolchain pinned in `rust-toolchain.toml` | Build `keyholder-mcp` (not needed with a release binary) |
| [OpenBao](https://openbao.org/docs/install/) (`bao`) | 2.7.x tested | The vault |
| An MCP client | Claude Code, Cursor, Codex... | The agent |

## 2. Install

**Release binary.** Download the archive for your system from [Releases](https://github.com/Mpaape/keyholder-mcp/releases) (Linux, macOS and Windows, amd64 and arm64). Each holds `keyholder-mcp` and `khcall`. The Linux binaries need glibc 2.35 or later (Ubuntu 22.04+, Debian 12+). Check it before extracting:

```bash
sha256sum --check --ignore-missing SHA256SUMS     # macOS: shasum -a 256 --check --ignore-missing SHA256SUMS
```

**From source:**

```bash
git clone https://github.com/Mpaape/keyholder-mcp.git
cd keyholder-mcp
cargo test --workspace --locked
cargo build --release --locked --bins
./target/release/keyholder-mcp -version
```

rustup installs the pinned toolchain on the first `cargo` call. The build needs a C compiler too, because the TLS library (`aws-lc`) is compiled from source. The result is `target/release/keyholder-mcp` and `target/release/khcall`, the optional debugging client (`.exe` on Windows).

Put both binaries somewhere on your `PATH`.

## 3. Start a vault

For a first try, the OpenBao **dev** server is enough. It keeps everything in memory, listens on `127.0.0.1:8200` without TLS and loses all data when it stops: never use it with real secrets.

```bash
bao server -dev -dev-root-token-id=root-dev
```

For real use, run a persistent OpenBao with TLS: [Persistent vault](server.md) sets one up step by step, and [Windows and WSL](windows-wsl.md) says where to run it.

## 4. Store a secret and a policy

**From the browser:** `keyholder-mcp console` does steps 4 and 5 on a page: sign in (with `root-dev` for this first try), keep the secret, and issue the session, with the configuration for your client filled in. See [Console](console.md), then go to step 7. The steps below do the same with the `bao` command line.


In another terminal, as the vault administrator:

```bash
export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=your-api-token
bao policy write my-project-read deploy/policy-project-read.hcl
```

The [policy](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-project-read.hcl) only allows reading and listing `secret/my-project/*`.

## 5. Issue a wrapped token

```bash
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

The printed value is a **wrapped** token: it can be unwrapped once, within 5 minutes, and the token inside lasts 8 hours at most. Give it to `keyholder-mcp` through `BAO_WRAPPING_TOKEN`. Why this is safer: [Temporary access](tutorials/access.md).

## 6. Connect your agent

Add `keyholder-mcp` to your MCP client with these variables. Exact steps for Claude Code, Cursor and Codex: [MCP clients](clients.md).

| Variable | Example |
| --- | --- |
| `BAO_ADDR` | `http://127.0.0.1:8200` |
| `BAO_WRAPPING_TOKEN` | the value from step 5 |
| `KEYHOLDER_SCOPE` | `my-project` |
| `KEYHOLDER_ALLOW` | `curl,aws,gcloud` |

## 7. Ask the agent

> List the credentials you have, then call https://api.example.com/health with the API token.

The agent calls `keyholder_list`, sees `vault://my-project/dev/API_TOKEN`, and calls `keyholder_run` with `{{vault://my-project/dev/API_TOKEN}}` in a header. The response it reads has the value masked.

## 8. Give the agent a secret that is not in the vault

Do not paste it into the conversation. In Claude Code, with the [prompt hook](clients.md#kh-hand-over-a-secret-from-the-chat) installed, type `/kh pw-fake-typed-in-the-chat`: Keyholder keeps the value in the vault, blocks the line before the model receives it, and shows you a `{{kh://<id>}}` reference to give the agent. With any other client, or to keep the value out of the chat client altogether, run `keyholder-mcp stash` in a terminal. How it works and its limits: [Configuration](configuration.md#kh-a-secret-handed-over-in-the-chat).

## Check without an agent

`khcall` is a minimal MCP client for debugging. It starts the server, calls tools in one session and prints JSON:

```bash
export BAO_ADDR=http://127.0.0.1:8200 KEYHOLDER_SCOPE=my-project KEYHOLDER_ALLOW=curl
BAO_WRAPPING_TOKEN=<wrapped token> khcall keyholder_status keyholder_list
```

The [quickstart tutorial](tutorials/quickstart.md) shows the full, real output.

## Next

- [Tutorials](tutorials/index.md): every behavior, with real outputs.
- [Configuration](configuration.md): every variable, tool and field.
- [Security model](security.md): what is protected and what is not.
