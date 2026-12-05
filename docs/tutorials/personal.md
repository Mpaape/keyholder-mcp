# Tutorial: a personal vault in one command

## Goal

At the end you will have a vault of your own on your machine, two API keys kept in it, and an agent that used them without seeing them, with no vault settings in its configuration. Then the machine "restarts", and the agent's next call works without you doing anything.

Every command and output below comes from a real run, recorded in `demo/tutorials/personal/expected/` and checked by `kh-tutorials check`. Every value is fake.

## In your machine

```bash
keyholder-mcp setup                    # once: makes the vault, registers Keyholder in Claude Code and Codex
keyholder-mcp set OPENAI_API_KEY       # asks the value without showing it
```

Restart Claude Code. Ask the agent for what you need: it lists the keys by name and uses `{{vault://me/keys/OPENAI_API_KEY}}` in its commands. That is all the configuration there is.

| Command | Does |
| --- | --- |
| `keyholder-mcp setup` | Makes the vault (once) and registers the server; run again, it shows the vault's state |
| `keyholder-mcp set NAME` | Keeps a value, asked without echo or read from a pipe; `work/NAME` puts it in the `work` group |
| `keyholder-mcp ls` | The references, never the values |
| `keyholder-mcp rm NAME` | Removes a value |
| `keyholder-mcp allow [CMD...]` | Shows the commands the agent may run, or adds some; `--remove CMD` takes one out |
| `keyholder-mcp console` | The same in the browser, already signed in |

## Run it

The tutorial needs `bao` on the PATH (`setup` downloads it when it is missing; the tutorial uses the one CI installs) and `curl`.

```bash
cargo run -p kh-tutorials -- run personal
cargo run -p kh-tutorials -- check personal
```

`KEYHOLDER_HOME` points at the run's own directory, so the tutorial does not touch your own vault, and `--no-client` keeps it out of your Claude Code. Source: [`tools/tutorials/src/tutorials/personal.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/personal.rs).

## 1. One command makes the vault

```text
--8<-- "demo/tutorials/personal/expected/01-setup.txt"
```

## 2. Keep API keys

```text
--8<-- "demo/tutorials/personal/expected/02-keep.txt"
```

## 3. The agent uses them, with no vault settings

```text
--8<-- "demo/tutorials/personal/expected/03-agent.txt"
```

## 4. After a restart, nothing to do

```text
--8<-- "demo/tutorials/personal/expected/04-restart.txt"
```

## What it set up

| Piece | Where | What it is |
| --- | --- | --- |
| OpenBao | `bin/<version>/bao` in the directory: the version Keyholder pins (2.7.3), downloaded for Linux, macOS or Windows and checked against the SHA-256 written in Keyholder | The vault, with integrated storage in `data/`, listening on `127.0.0.1:18200` (the next free port above it if that one is taken) |
| `keyholder.json` | The directory, mode 0600 | The unseal key, a token that manages only the `me` project, and the allowed commands |
| The root token | Nowhere | Revoked at the end of `setup` |
| The agent's token | The server's memory | Made at each start, reads and lists `me` only, renewed while the server runs, expires 7 days after it stops |

The directory is `KEYHOLDER_HOME`, by default `~/.local/share/keyholder` (`~/Library/Application Support/keyholder` on macOS, `%LOCALAPPDATA%\keyholder` on Windows). When `BAO_ADDR` is set, Keyholder uses that vault instead, as before.

## Updates

```bash
keyholder-mcp update
```

installs the latest Keyholder release in place of the one you run (checked against the release's `SHA256SUMS`), then brings the vault's OpenBao to the version that release pins. Restart Claude Code afterwards.

Each Keyholder release pins one OpenBao version, with the checksum of each archive written in its code. When it pins a newer one than the vault runs, it installs it next to the old one (`bin/2.7.3/bao`) and:

- `setup` and `update` stop the vault and start it again with the new version at once, then remove the old binary (a vault started by Keyholder 0.8, which wrote no pid file, is found by its command line);
- `set`, `ls` and `rm` install it, and the vault runs it from its next start;
- the MCP server never downloads: it starts the vault with what is installed, so a client is never kept waiting.

A vault never goes back to an older OpenBao: a Keyholder that pins an older one keeps the newer binary. A `bao` of your own, named by `KEYHOLDER_BAO` when the vault was made, is never replaced; `setup` shows its version.

**What it protects, and what not.** Your keys stay out of the chat, of the agent's context and of files in your projects, and are encrypted on disk. `keyholder.json` opens them: anyone with your user on the machine can read it, as they can read your `~/.ssh`. Do not let a command print it; see [Security](../security.md).
