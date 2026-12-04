# MCP clients

`keyholder-mcp` speaks MCP over **stdio**, so any MCP client can start it. This page shows Claude Code, Cursor and Codex.

## Keep the token out of config files

Every client below can read the wrapped token from your shell environment instead of a file. Export it in the terminal that starts the client:

```bash
export BAO_WRAPPING_TOKEN="$(bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token)"
```

Even if it ends up in a file, a wrapped token is single use: once `keyholder-mcp` unwraps it, the value is worthless. Each server start needs a fresh one, and that is how access is renewed outside the chat.

## Claude Code

With the CLI ([official docs](https://code.claude.com/docs/en/mcp)):

```bash
claude mcp add \
  --env BAO_ADDR=http://127.0.0.1:8200 \
  --env KEYHOLDER_SCOPE=my-project \
  --env KEYHOLDER_ALLOW=curl,aws,gcloud \
  --transport stdio --scope project \
  keyholder -- keyholder-mcp
```

The server name must not come right after an `--env`, or the CLI reads it as another `KEY=value`; keep `--transport` or `--scope` in between. With `--scope project` the entry is written to `.mcp.json`; add the `BAO_WRAPPING_TOKEN` line shown below so the token comes from your environment.

In `.mcp.json` at the project root, Claude Code expands `${VAR}` from your environment:

```json
{
  "mcpServers": {
    "keyholder": {
      "type": "stdio",
      "command": "keyholder-mcp",
      "env": {
        "BAO_ADDR": "http://127.0.0.1:8200",
        "BAO_WRAPPING_TOKEN": "${BAO_WRAPPING_TOKEN}",
        "KEYHOLDER_SCOPE": "my-project",
        "KEYHOLDER_ALLOW": "curl,aws,gcloud"
      }
    }
  }
}
```

Check it with `claude mcp get keyholder` or `/mcp` inside Claude Code.

### `/kh`: hand over a secret from the chat

When the agent needs a secret that is not in the vault, a prompt hook lets you type it in the chat without the model receiving it. Add a `UserPromptSubmit` hook ([official docs](https://code.claude.com/docs/en/hooks)) to `.claude/settings.json` (project) or `~/.claude/settings.json`:

```json
{
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [ { "type": "command", "command": "keyholder-mcp stash --hook" } ] }
    ]
  }
}
```

`keyholder-mcp` must be on the `PATH` Claude Code runs its hooks with. Then type the value after `/kh`:

```text
/kh pw-fake-typed-in-the-chat
```

The hook hands the value to the Keyholder server of that project and blocks the prompt, so the line never reaches the model. Your screen shows:

```text
Keyholder kept the value in the vault as {{kh://k7f3a9qd}} (expires in 1h). It was not sent to the model. Now tell the agent what to do with it, by that reference.
```

Then ask for what you need by that reference, for example "log in to the staging API with `{{kh://k7f3a9qd}}`". Any prompt that is not a `/kh` line passes untouched.

- **Systems:** Linux, macOS and WSL. On native Windows the hook still blocks the line and says so.
- **What still receives the line:** Claude Code itself and every other `UserPromptSubmit` hook installed on the machine. With a memory or logging tool that has such a hook, use `keyholder-mcp stash` in a terminal instead.
- **Without the hook:** Keyholder never sees the line and holds nothing back. Install the hook before using `/kh`.

How it works and every option: [Configuration](configuration.md#kh-a-secret-handed-over-in-the-chat). The limits, stated plainly: [Security model](security.md#a-secret-typed-in-the-chat-kh).

## Cursor

In `.cursor/mcp.json` (project) or `~/.cursor/mcp.json` (global) ([official docs](https://cursor.com/docs/mcp)); Cursor expands `${env:NAME}`:

```json
{
  "mcpServers": {
    "keyholder": {
      "type": "stdio",
      "command": "keyholder-mcp",
      "env": {
        "BAO_ADDR": "http://127.0.0.1:8200",
        "BAO_WRAPPING_TOKEN": "${env:BAO_WRAPPING_TOKEN}",
        "KEYHOLDER_SCOPE": "my-project",
        "KEYHOLDER_ALLOW": "curl,aws,gcloud"
      }
    }
  }
}
```

## Codex

In `~/.codex/config.toml` ([official docs](https://developers.openai.com/codex/mcp)); `env_vars` forwards variables from your environment:

```toml
[mcp_servers.keyholder]
command = "keyholder-mcp"
env_vars = ["BAO_WRAPPING_TOKEN"]

[mcp_servers.keyholder.env]
BAO_ADDR = "http://127.0.0.1:8200"
KEYHOLDER_SCOPE = "my-project"
KEYHOLDER_ALLOW = "curl,aws,gcloud"
```

Or with the CLI:

```bash
codex mcp add keyholder --env BAO_ADDR=http://127.0.0.1:8200 --env KEYHOLDER_SCOPE=my-project \
  --env KEYHOLDER_ALLOW=curl,aws,gcloud -- keyholder-mcp
```

Codex asks before each MCP tool call. `codex exec` cannot ask, so every call fails with `MCP tool call requires approval, but approval policy is never` unless the server's tools are approved in the config:

```toml
[mcp_servers.keyholder]
default_tools_approval_mode = "approve"
```

The guardrails still apply: `KEYHOLDER_ALLOW` and `KEYHOLDER_SCOPE` decide what runs, not the approval.

## Other clients

Any client that starts a stdio server with a command and environment variables works: the command is `keyholder-mcp`, with no arguments, and the variables are in [Configuration](configuration.md#environment-variables).

The `/kh` line works in Claude Code only: it needs a prompt hook that can block. With any other client, hand a secret over from a terminal: [`keyholder-mcp stash`](configuration.md#keyholder-mcp-stash).

## What the agent sees

| Tool | Returns |
| --- | --- |
| `keyholder_status` | Vault and session status, TTL, policies; never the token |
| `keyholder_list` | `vault://` reference names in the scope, and the `kh://` names of the values the user handed over |
| `keyholder_run` | Exit code, masked stdout and stderr, references used |

Inputs and outputs field by field: [Configuration → Tools](configuration.md#tools).

> [!NOTE]
> **Verified**
>
> The commands and file formats on this page come from each client's official documentation, linked above. The tutorials exercise the server with `khcall`; the clients themselves were not run in CI. The `/kh` hook was tested with Claude Code 2.1.336.
