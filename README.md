# Keyholder MCP

[![CI](https://github.com/Mpaape/keyholder-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/Mpaape/keyholder-mcp/actions/workflows/ci.yml)
[![Docs](https://github.com/Mpaape/keyholder-mcp/actions/workflows/docs.yml/badge.svg)](https://mpaape.github.io/keyholder-mcp/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Let AI agents use your credentials without ever seeing them.**

[Português](README.pt-BR.md) · [Documentation](https://mpaape.github.io/keyholder-mcp/) · [Tutorials](https://mpaape.github.io/keyholder-mcp/tutorials/) · [Slides](https://mpaape.github.io/keyholder-mcp/deck/)

Keyholder MCP is an [MCP](https://modelcontextprotocol.io) server over [OpenBao](https://openbao.org). The agent sees credential **names** and asks to run commands with them; the value is filled in only when the command runs (late binding), and the output comes back with the value masked. Access is temporary: a wrapped, single-use token with a TTL.

![One request: the API receives the token, the agent reads a label in its place](https://mpaape.github.io/keyholder-mcp/assets/demo.svg)

```text
agent asks:   curl -H "Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}" https://api.example.com/health
agent reads:  api says: hello, caller with header Authorization: Bearer [hidden:vault://my-project/dev/API_TOKEN]
```

> Status: v0.9.0, all Rust, with a personal vault in one command and a browser console. Tested end to end against OpenBao 2.7.3, HashiCorp Vault 2.2.2, PostgreSQL and the real programs (curl, ssh, sudo, su, git, pass, psql, the AWS CLI); every tutorial is a real, re-checked run.

## Tools

| Tool | Does | Returns |
| --- | --- | --- |
| `keyholder_status` | Vault and session status | Sealed or not, remaining TTL, policies; never the token |
| `keyholder_list` | References in the project scope, and the values the user handed over with `/kh` | `vault://` and `kh://` names only |
| `keyholder_run` | Runs an allowed command with `{{vault://...}}` or `{{kh://...}}` in `args`, `env`, `files`, `stdin`, `askpass`, `prompts` or `ssh_keys`, and cloud `credentials` made for the run | Exit code, masked stdout and stderr, references used |

## Quick start

Download `keyholder-mcp` for Linux, macOS or Windows from [Releases](https://github.com/Mpaape/keyholder-mcp/releases), put it on your `PATH`, and run:

```bash
keyholder-mcp setup                    # once: a vault of your own on this machine, registered in Claude Code and Codex
keyholder-mcp set OPENAI_API_KEY       # asks the value without showing it; repeat for every key
```

Restart Claude Code and ask the agent for what you need. It sees `{{vault://me/keys/OPENAI_API_KEY}}`, never the key. `setup` installs [OpenBao](https://openbao.org) by itself (the version Keyholder pins, for Linux, macOS or Windows, checked against checksums written in Keyholder), keeps the vault's data in your data folder (`~/.local/share/keyholder` on Linux, `~/Library/Application Support/keyholder` on macOS, `%LOCALAPPDATA%\keyholder` on Windows), and leaves it running in the background; after a restart the next agent call starts and unseals it, so there is nothing else to configure. When a key is missing, the agent asks you to run `keyholder-mcp set NAME`. `keyholder-mcp ls` lists the keys, `rm` removes one, and `keyholder-mcp console` does both in the browser. The agent may run `curl wget http gh git ssh scp rsync aws gcloud az kubectl helm docker psql mysql redis-cli`; `keyholder-mcp allow` shows that list, `allow NAME` adds one and `allow --remove NAME` takes one out. `keyholder-mcp update` installs the latest Keyholder and brings OpenBao to the version it pins; the vault never goes back to an older one. On Windows, pipe the value to `set`: its prompt there shows what you type. See the [personal vault tutorial](https://mpaape.github.io/keyholder-mcp/tutorials/personal/).

### With a vault you already run

Download `keyholder-mcp` (and the `khcall` debugging client) for Linux, macOS or Windows from [Releases](https://github.com/Mpaape/keyholder-mcp/releases) and check it against `SHA256SUMS`, or build it with [Rust](https://rustup.rs) and a C compiler. The Linux binaries need glibc 2.35 or later (Ubuntu 22.04+, Debian 12+). You also need [OpenBao](https://openbao.org/docs/install/).

```bash
cargo build --release --locked --bins              # into target/release/; or use a release binary

bao server -dev -dev-root-token-id=root-dev        # in-memory, never with real secrets: see Persistent vault

export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=your-api-token
bao policy write my-project-read deploy/policy-project-read.hcl
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

Then add `keyholder-mcp` to your MCP client with `BAO_ADDR`, `BAO_WRAPPING_TOKEN`, `KEYHOLDER_SCOPE=my-project` and `KEYHOLDER_ALLOW=curl`. Full walkthrough: [Getting started](https://mpaape.github.io/keyholder-mcp/getting-started/). Client setup for Claude Code, Cursor and Codex: [MCP clients](https://mpaape.github.io/keyholder-mcp/clients/).

**Rather use the browser?** `keyholder-mcp console` opens a local page where you sign in to the vault (token, user and password, LDAP or AppRole), keep the project's values by name, and issue the agent's session with the configuration for your client filled in. See [Console](https://mpaape.github.io/keyholder-mcp/console/).

## Handing over a secret in the chat

When the agent needs a secret that is not in the vault, do not paste it into the conversation. In Claude Code, type `/kh pw-fake-typed-in-the-chat`: a prompt hook keeps the value in the session's private corner of the vault and blocks the line, so the model never receives it. The agent gets a `{{kh://<id>}}` reference that works like any other and expires after an hour. The hook, in `.claude/settings.json`:

```json
{
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [ { "type": "command", "command": "keyholder-mcp stash --hook" } ] }
    ]
  }
}
```

Linux, macOS and WSL. The line is still typed into the chat client, so other prompt hooks installed on the machine receive it too; `keyholder-mcp stash`, run in a terminal, keeps the value out of the chat client altogether. See the [tutorial](https://mpaape.github.io/keyholder-mcp/tutorials/handover/) and the limits in the [security model](https://mpaape.github.io/keyholder-mcp/security/).

## Passwords a program asks for

Not every program takes a password as an argument. `keyholder_run` gives each one its credential the way it wants it:

| The program asks | Field | Example |
| --- | --- | --- |
| through a helper: ssh with a password or a key's passphrase, `sudo -A`, git | `askpass` | `{"command":"ssh","args":["deploy@host","whoami"],"askpass":"{{vault://my-project/ssh/PASSWORD}}"}` |
| on standard input: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` | `{"command":"sudo","args":["-S","-p","","id"],"stdin":"{{vault://my-project/sudo/PASSWORD}}\n"}` |
| on its terminal and nowhere else | `prompts` | `{"command":"ssh","args":["deploy@host","whoami"],"prompts":[{"prompt":"password:","answer":"{{vault://my-project/ssh/PASSWORD}}"}]}` |
| for a private key: ssh, scp, git over SSH | `ssh_keys` | `{"command":"ssh","args":["deploy@host","whoami"],"ssh_keys":["{{vault://my-project/ssh/PRIVATE_KEY}}"]}` |

With `ssh_keys` the key lives in an ssh-agent started for that run and stopped after it; it is never a file. The [logins tutorial](https://mpaape.github.io/keyholder-mcp/tutorials/logins/) runs all of it against a real SSH server, sudo, su and git.

## Your password manager as the store

No vault? One variable names the command that prints an entry of the store you already use, and the agent uses the entries by reference:

```bash
KEYHOLDER_PROVIDER_PASS='["pass","show","{key}"]'        # then: {{ext://pass/work/github#1}}
KEYHOLDER_PROVIDER_OP='["op","read","op://{key}"]'       # then: {{ext://op/Private/github/password}}
```

The same works for Bitwarden, the macOS Keychain, GNOME Keyring and the cloud secret managers: see [Providers](https://mpaape.github.io/keyholder-mcp/configuration/#providers). The [tutorial](https://mpaape.github.io/keyholder-mcp/tutorials/providers/) runs it against the real `pass`.

## Cloud credentials

With OpenBao's AWS or GCP secrets plugin, `credentials: ["aws:aws/creds/deploy"]` gives the AWS CLI a key created for that run and revoked when it ends; `gcp:` gives gcloud an access token file. See [Cloud credentials](https://mpaape.github.io/keyholder-mcp/tutorials/cloud/).

## Guarantees and limits

- Values never pass through MCP messages; the executed command does receive them, as any real use of a credential does.
- Commands run without a shell, only if named in `KEYHOLDER_ALLOW`, and only with references inside `KEYHOLDER_SCOPE`.
- `BAO_*`, `VAULT_*` and `KEYHOLDER_*` never reach the child process.
- Masking covers the value and its common encodings (base64, hexadecimal, URL), not every transformation. Never allow shells or interpreters (`sh`, `bash`, `python`, `env`).
- A `/kh` line never reaches the model; the chat client and other prompt hooks on the machine do receive it.
- It does not protect against a hostile agent running as your own OS user.

Details: [Security model](https://mpaape.github.io/keyholder-mcp/security/).

## How it compares

Other MCP servers for OpenBao and Vault ([mcp-vault](https://github.com/Cloud-Temple/mcp-vault), [openbao-mcp](https://github.com/Knuckles-Team/openbao-mcp), HashiCorp's [vault-mcp-server](https://github.com/hashicorp/vault-mcp-server)) give the agent tools to read and manage the vault, so the model can receive secret values. Keyholder has no tool that reads a value: the agent only uses credentials, through commands, and reads masked output. Side by side, with sources: [How it compares](https://mpaape.github.io/keyholder-mcp/comparison/).

## Documentation

| Page | Content |
| --- | --- |
| [Getting started](https://mpaape.github.io/keyholder-mcp/getting-started/) | From zero to an agent using a credential |
| [Console](https://mpaape.github.io/keyholder-mcp/console/) | The page in your browser to sign in, keep values and issue sessions |
| [Tutorials](https://mpaape.github.io/keyholder-mcp/tutorials/) | Quickstart, the console, temporary access, guardrails, masking, handing over a secret, logins (ssh, sudo, su, git), password managers, vault logins, engines, databases, gh / AWS CLI / gcloud, HashiCorp Vault, cloud, persistent vault; real outputs |
| [Persistent vault](https://mpaape.github.io/keyholder-mcp/server/) | OpenBao with data on disk, TLS and unsealing, for real secrets |
| [Configuration](https://mpaape.github.io/keyholder-mcp/configuration/) | Every variable, tool and field |
| [Security model](https://mpaape.github.io/keyholder-mcp/security/) | What is protected and what is not |
| [Architecture](https://mpaape.github.io/keyholder-mcp/architecture/) | Components, access flow, modules |
| [Specification](https://mpaape.github.io/keyholder-mcp/spec/) | Requirements, decisions, acceptance criteria, roadmap |
| [Code review](https://mpaape.github.io/keyholder-mcp/review/) | AurumCode rules for security, review and SOLID |

The site sources are in [`docs/`](docs/) (English) and [`docs/pt-BR/`](docs/pt-BR/) (Portuguese).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Every pull request is reviewed by [AurumCode](https://github.com/Mpaape/AurumCode) with the rules in [`.aurumcode/skills/`](.aurumcode/skills/). Security issues: [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE).
