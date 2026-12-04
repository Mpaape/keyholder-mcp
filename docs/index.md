# Your AI agent uses the credential. It never sees it.

<p class="lede">Keyholder MCP is an <a href="https://modelcontextprotocol.io">MCP</a> server over <a href="https://openbao.org">OpenBao</a> or HashiCorp Vault, or over the password manager you already use. The agent writes a reference; Keyholder puts the real value into the command only when it runs, and hands the output back with the value masked. Access ends on its own.</p>

<p class="actions"><a href="getting-started.md">Get started</a><a href="console.md">Console</a><a href="tutorials/index.md">Tutorials</a><a href="https://github.com/Mpaape/keyholder-mcp/releases">Download</a></p>

<!-- kh:demo -->

## Why not just give the agent the key

Agents need API keys, passwords, cloud credentials and tokens to do real work. Pasted into the chat, a `.env` file or a command the model writes, a credential ends up in the transcript, in logs and in places you will forget. The other OpenBao and Vault MCP servers we found have a tool that reads a secret for the model. Keyholder has none: the model only ever holds names.

## A run, start to finish

1. **You store the secret.** In OpenBao, one path per project, with the OpenBao web UI or the `bao` CLI, outside the chat.
2. **You issue a session.** A wrapped, single-use token with a TTL, given to `keyholder-mcp` through its environment.
3. **The agent runs a command.** It sends `{{vault://…}}`. Keyholder resolves it at execution, runs an allowed command without a shell, and masks the output.
4. **Access ends.** At the TTL every call fails with a clear message. You renew outside the chat; the agent cannot.

## Every way a program takes a credential

| The program takes it | You write in `keyholder_run` | Shown in |
| --- | --- | --- |
| in an argument or a header: curl and most API clients | a placeholder in `args` | [Quickstart](tutorials/quickstart.md) |
| in an environment variable: `GH_TOKEN`, `PGPASSWORD` | a placeholder in `env` | [Configuration](configuration.md#keyholder_run) |
| from a file: `curl -K`, `ssh -i`, a kubeconfig | `files`, and `{{file:NAME}}` for its path | [Quickstart](tutorials/quickstart.md) |
| on standard input: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` | [Logins](tutorials/logins.md) |
| by asking a helper: ssh with a password, `sudo -A`, git | `askpass` | [Logins](tutorials/logins.md) |
| as a private key: ssh, scp, git over SSH | `ssh_keys`, an agent for that run | [Logins](tutorials/logins.md) |
| by asking on its terminal and nowhere else | `prompts`, typed on a terminal of the run | [Logins](tutorials/logins.md) |
| in a variable or a file of gh, the AWS CLI or gcloud | `env` or `files`, and the commands that print it stay masked | [gh, the AWS CLI and gcloud](tutorials/clis.md) |
| as cloud credentials made for one run: aws, gcloud | `credentials` | [Cloud credentials](tutorials/cloud.md) |
| as a one-time code, a certificate or a database user made for the run | `{{bao://path#field}}` | [Secrets made when they are used](tutorials/engines.md) |
| from your password manager: pass, 1Password, Bitwarden, a keychain | `{{ext://provider/entry}}`, with no vault needed | [A password manager as the store](tutorials/providers.md) |
| from you, typed in the chat without the model seeing it | `/kh`, then `{{kh://id}}` | [Handing over a secret](tutorials/handover.md) |

## What it protects, and what it does not

**Protects**

- Values stay out of the chat, tool results, errors and logs, as they are and in base64, hexadecimal and URL encoding.
- A leaked session token dies with its TTL; a wrapped token works once.
- Only commands you name run, and never through a shell.
- References outside the project scope are refused.
- A secret you type as `/kh ...` in Claude Code is kept in the vault and never sent to the model.

**Does not**

- Hide the value from the command it runs: that command needs it.
- Catch every transformation of a value: an allowed interpreter can still escape the mask, as [the masking tutorial](tutorials/masking.md) shows.
- Hide a `/kh` line from the chat client itself, or from other prompt hooks installed on the machine.
- Stop a hostile agent running as your own OS user.

The full list is in the [security model](security.md), and how it differs from the other vault MCP servers is in [How it compares](comparison.md).

## Start in five minutes

```bash
bao server -dev -dev-root-token-id=root-dev        # in-memory, for a first try
export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=your-api-token
bao policy write my-project-read deploy/policy-project-read.hcl
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

Then add `keyholder-mcp` to [Claude Code, Cursor or Codex](clients.md) with that wrapped token. Every step, explained: [Getting started](getting-started.md). Every behaviour, with real output: [Tutorials](tutorials/index.md). For real secrets, run a [persistent vault](server.md).

Version <!-- kh:version -->, MIT licensed, written in Rust. [Source, issues and releases on GitHub](https://github.com/Mpaape/keyholder-mcp).
