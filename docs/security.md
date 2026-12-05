# Security model

Keyholder reduces how far a credential leak can go: values stay out of the conversation, access expires, and only named commands in one project can use them. It does **not** stop a hostile agent that already runs as your operating system user. This page says exactly where the line is.

## What is protected

| Threat | Mitigation | Where it is shown |
| --- | --- | --- |
| The value shows up in the chat, a tool description or a tool result | Tools return names and status only; output is masked | [Quickstart](tutorials/quickstart.md) |
| The value lands in logs or errors | The audit line carries command, references and exit code; vault errors are reduced to a status code | [Configuration](configuration.md#audit-trail) |
| A permanent credential leaks | Session token with TTL and hard maximum (`-explicit-max-ttl`) | [Temporary access](tutorials/access.md) |
| The token is intercepted on its way to the server | Response wrapping: single use, short TTL; a failed unwrap reveals interception | [Temporary access](tutorials/access.md) |
| The agent reaches another project's secrets | `KEYHOLDER_SCOPE` checked before any read, even if the vault policy is broad | [Guardrails](tutorials/guardrails.md) |
| The agent runs arbitrary code with the secret | Allow list by exact name; no shell; no path | [Guardrails](tutorials/guardrails.md) |
| Special characters in a secret become code | Arguments go to `exec` as a list | [Configuration](configuration.md#keyholder_run) |
| A command prints a credential the server inherited (`gh auth token` with `GH_TOKEN` in the server's environment) | Credential variables of gh, the AWS CLI and gcloud are not passed on; a run gets them only from its request | [Command-line tools](tutorials/clis.md) |
| A command saves a value from the vault and a later run prints it | Every value runs resolved stays masked for the session, and the project's stored values are read when it starts | [Command-line tools](tutorials/clis.md) |
| The child process reads the vault token | `BAO_*`, `VAULT_*`, `KEYHOLDER_*` removed from its environment | [Guardrails](tutorials/guardrails.md) |
| The agent redirects the child to another vault | Reserved variable names refused in `env` | [Guardrails](tutorials/guardrails.md) |
| A runaway command | Timeout and 64 KiB output cap | [Configuration](configuration.md#keyholder_run) |
| A cloud key outlives the task | Dynamic credentials read at execution and revoked when the command ends (AWS IAM users are deleted) | [Cloud credentials](tutorials/cloud.md) |
| The agent picks any engine path | Dynamic paths must be listed in `KEYHOLDER_DYNAMIC`, checked before the read | [Cloud credentials](tutorials/cloud.md) |
| A secret that is not in the vault gets pasted into the chat | `/kh`: a prompt hook keeps the value in the vault and blocks the line before the model receives it | [Handing over a secret](tutorials/handover.md) |
| Another session or token reads a value handed over with `/kh` | The value is in the session token's own cubbyhole, which no other token can read; it expires and dies with the token | [Handing over a secret](tutorials/handover.md) |

## Compared with other MCP servers

The other OpenBao and Vault MCP servers we found expose a tool that reads a secret for the model; Keyholder has none. See [How it compares](comparison.md).

## Known limits

These are not bugs; they are the edge of what this design can do.

- **The executed command receives the value.** Any real use of a credential does. The guarantee is about the conversation with the model, not the process that uses the secret.
- **Masking covers the forms it knows.** The value as it is, and in base64, hexadecimal, URL encoding and as a JSON string. An allowed interpreter can transform it some other way and escape; the [masking tutorial](tutorials/masking.md) demonstrates it. Keep shells and interpreters out of `KEYHOLDER_ALLOW`.
- **A login the person made on the machine is not masked.** gh, the AWS CLI and gcloud find their own stored logins (`gh auth login`, `~/.aws/credentials`, `gcloud auth login`), and Keyholder does not know those values. Give the server configuration directories of its own: [The machine's own logins](configuration.md#the-machines-own-logins).
- **The personal vault's key file opens it.** `keyholder.json`, written by `keyholder-mcp setup` with mode 0600, holds the unseal key and a token that manages the `me` project. Anyone with your user on the machine can read it, as they can read `~/.ssh`; a command that prints it puts the keys within reach. It is never passed to a command, and the agent's own token only reads.
- **A hostile agent with your OS user can bypass the boundary.** It could read the server's memory or start processes outside MCP. Keyholder does not run as a separate user.
- **KV secrets have no lease.** A static secret is valid until you rotate it; only the session token expires. Use [dynamic credentials](configuration.md#dynamic-credentials) where the cloud allows it.
- **Not every dynamic credential can be revoked.** AWS STS credentials and GCP access tokens only expire (at least 15 minutes for STS, up to an hour for GCP tokens). Prefer AWS `iam_user` roles when the key must die with the command.
- **A `/kh` line is typed into the chat client.** The model does not get it, but the client and other prompt hooks on the machine do; and `/kh` works on Linux, macOS and WSL, in Claude Code. The [next section](#a-secret-typed-in-the-chat-kh) has every limit.

## A secret typed in the chat (`/kh`)

`/kh <value>` hands the agent a secret that is not in the vault, without pasting it into the conversation. How it works: [Configuration](configuration.md#kh-a-secret-handed-over-in-the-chat).

What it protects:

- **The model does not receive the line.** A prompt hook sees it first and blocks the prompt. A blocked prompt costs zero model turns.
- **The hook fails closed.** Once a line is a `/kh` line it is always blocked, even when no session could take the value.
- **The value is private to the session.** It is kept in the session token's own cubbyhole in OpenBao: no other token, not even root, can read it, and OpenBao destroys it when the token expires or is revoked. It also expires after `KEYHOLDER_TEMP_TTL`.
- **The reference, never the value.** The hook's answer, `keyholder_list`, the audit line and every error carry `kh://<id>` only. Output is masked as with any reference.
- **The way in is local and private.** The value goes from the hook to the server over a Unix socket in a directory only your user can enter (mode 0700), and the peer must be the same OS user.

Its limits, verified by testing against Claude Code 2.1.336:

1. **Linux, macOS and WSL only.** The hook and the server talk over a Unix socket. On native Windows the hook still blocks the line and says so; use WSL.
2. **Claude Code only, for the `/kh` line.** It needs a prompt hook that can block. With other clients, use `keyholder-mcp stash` in a terminal.
3. **The line is typed into the chat client.** The model does not get it, but the client itself and **other prompt hooks installed on the machine receive the same line**. A memory or logging tool with its own `UserPromptSubmit` hook will record the value and may replay it to the model later. Claude Code's documentation also says a blocked prompt can remain in local files such as prompt history. If such tools are installed, use `keyholder-mcp stash` in a terminal instead.
4. **The same limits as every reference.** The executed command receives the value, and masking covers the value and its common encodings, not every transformation.

`keyholder-mcp stash`, run in a terminal in the project directory, is the safest way: it reads the value without echo and the value never touches the chat client.

No MCP prompt is offered for this, on purpose: tested with Claude Code 2.1, the arguments of an MCP prompt are sent to the model.

## Execution modes

| Mode | What it is | Guarantee |
| --- | --- | --- |
| **A. Runner** (this project) | The agent sends a command with references; keyholder resolves and runs it | The value never passes through the conversation |
| B. Native tools | AWS CLI, gcloud or ssh-agent read credentials through their own mechanisms | The value may sit in that tool's process and debug output; no absolute isolation is promised |
| C. Browser | A local component fills a form field | Depends on whether the agent can read the page afterwards; out of scope |

An integration without safe late binding must say so instead of pretending the credential never reached the process.

## Second factor

OpenBao's [Login MFA](https://openbao.org/docs/auth/login-mfa/) supports TOTP (built in, free) as well as Duo, Okta and PingID (third-party services). Enforce it on the login you use to issue wrapped tokens. The OpenBao documentation warns that built-in MFA does not prevent TOTP brute force by default and recommends per-client rate limits on `/sys/mfa/validate`; it allows 5 consecutive failed TOTP validations by default. Use OpenBao 2.3.2 or later: earlier versions accepted TOTP codes with whitespace (CVE-2025-55003, reported by secondary sources).

## Reporting a vulnerability

See [SECURITY.md](https://github.com/Mpaape/keyholder-mcp/blob/main/SECURITY.md): use GitHub's private vulnerability report, not a public issue.
