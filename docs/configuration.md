# Configuration

`keyholder-mcp` has no config file and no flags besides `-version`. Everything comes from environment variables set by the MCP client that starts it. Two subcommands share the binary: [`exec`](#exec-a-service-with-secrets-in-its-environment) and [`stash`](#keyholder-mcp-stash).

## Environment variables

| Variable | Default | Meaning |
| --- | --- | --- |
| `BAO_ADDR` | `https://127.0.0.1:8200` | Vault address |
| `BAO_WRAPPING_TOKEN` | — | Wrapped, single-use token. **Preferred.** Unwrapped once at startup |
| `BAO_TOKEN` | — | Plain token. Accepted for local testing; prefer the wrapped token |
| `KEYHOLDER_HOME` | `$XDG_DATA_HOME/keyholder`, else `~/.local/share/keyholder`; `~/Library/Application Support/keyholder` on macOS; `%LOCALAPPDATA%\keyholder` on Windows | The personal vault's directory ([tutorial](tutorials/personal.md)). With `BAO_ADDR` unset and a vault made there by `keyholder-mcp setup`, the server starts and unseals it, uses a token that only reads its project `me`, and takes `KEYHOLDER_SCOPE` and `KEYHOLDER_ALLOW` from it when they are unset |
| `KEYHOLDER_BAO` | — | A `bao` of your own for a new personal vault, instead of the OpenBao Keyholder installs and updates. Keyholder never replaces it |
| `KEYHOLDER_KV_MOUNT` | `secret` | KV **v2** mount that holds the secrets |
| `KEYHOLDER_SCOPE` | empty (everything) | Path prefix of the project. References outside it are refused and not listed. Leaving it empty logs a warning |
| `KEYHOLDER_ALLOW` | empty (nothing) | Commands the agent may run, comma separated, by exact name: `curl,aws,gcloud` |
| `KEYHOLDER_DYNAMIC` | empty (none) | OpenBao paths of [dynamic secrets](#dynamic-credentials) the agent may use, comma separated, by exact path: `aws/creds/deploy,gcp/roleset/viewer/token` |
| `KEYHOLDER_TIMEOUT` | `5m` | Maximum time per run, a duration |
| `KEYHOLDER_TEMP_TTL` | `1h` | How long a value handed over with [`/kh`](#kh-a-secret-handed-over-in-the-chat) is kept, a duration |
| `KEYHOLDER_PROVIDER_<NAME>` | — | A [provider](#providers): the command that prints one entry of a store outside the vault, as a JSON list with `{key}` |

A duration is a number with a unit. The units are `ms`, `s`, `m` and `h`, and they may be combined: `30s`, `2m`, `1h30m`.

The vault client reads these variables of the `bao` CLI, each with its `VAULT_` spelling as a fallback (`VAULT_ADDR`, `VAULT_CACERT`...):

| Variable | Meaning |
| --- | --- |
| `BAO_ADDR`, `BAO_WRAPPING_TOKEN`, `BAO_TOKEN` | Address and token, as above |
| `BAO_NAMESPACE` | Namespace sent with every request |
| `BAO_CACERT`, `BAO_CAPATH` | A CA certificate file, or a directory of them, in PEM. When set, only that CA is trusted; otherwise the operating system's trust store is used |
| `BAO_CLIENT_CERT`, `BAO_CLIENT_KEY` | Client certificate and its key, in PEM, for a vault that asks for one |
| `BAO_SKIP_VERIFY` | `1`, `t` or `true` turns certificate verification off. For local tests only |
| `BAO_CLIENT_TIMEOUT` | Time limit of each request to the vault, a duration or a number of seconds. Default `60s` |

Other variables of the `bao` CLI (for example `BAO_TLS_SERVER_NAME`, `BAO_MAX_RETRIES`) are not read. A vault on a loopback address is never reached through a proxy from the environment.

At startup the server removes `BAO_WRAPPING_TOKEN`, `BAO_TOKEN` and `VAULT_TOKEN` from its own environment, and every child process gets an environment without `BAO_*`, `VAULT_*` and `KEYHOLDER_*`.

> [!CAUTION]
> **Never allow shells or interpreters**
>
> `KEYHOLDER_ALLOW` must not contain `sh`, `bash`, `zsh`, `cmd`, `powershell`, `python`, `python3`, `node`, `env`, `printenv` or anything that runs code it receives. With them the agent can print or encode a secret; see [Masking and its limit](tutorials/masking.md).

## References

A reference names one field of one secret in the KV:

```text
vault://my-project/dev/API_TOKEN
        └─── path ───┘ └─ key ─┘
```

- **path**: the secret path inside the mount (`secret/my-project/dev` → `my-project/dev`).
- **key**: the field inside that secret.
- Segments use `A-Z a-z 0-9 _ . @ -`; empty segments, `.` and `..` are refused.
- The value must be text.

In `keyholder_run`, a reference goes inside a placeholder, `{{vault://path/KEY}}`, anywhere inside an argument, an environment value or a file value. Several placeholders can appear in one string.

A **dynamic** reference names one field of a secret OpenBao creates when it is read, such as an AWS credential:

```text
bao://aws/creds/deploy#access_key
      └── path ─────┘ └─ field ─┘
```

The path is relative to the OpenBao root, not to the KV mount, and must be listed in `KEYHOLDER_DYNAMIC`. Within one run each path is read once, so `#access_key` and `#secret_key` come from the same credential. See [Dynamic credentials](#dynamic-credentials).

An **external** reference names an entry of a [provider](#providers), a store outside the vault:

```text
ext://pass/work/github#1
      └ provider ┘└ entry ┘ └ line or field, optional
```

A **temporary** reference names a value the user handed over in the chat:

```text
kh://k7f3a9qd
     └─ id ─┘
```

Keyholder makes the id when it keeps the value. The reference belongs to the session that received it: it is not subject to `KEYHOLDER_SCOPE`, no other session can use it, and it expires. See [`/kh`](#kh-a-secret-handed-over-in-the-chat).

## Tools

### `keyholder_status`

No input. Output:

| Field | Meaning |
| --- | --- |
| `addr` | Vault address |
| `initialized`, `sealed`, `server_version` | From `sys/health` |
| `kv_mount`, `scope` | The configuration in use |
| `token_ttl_seconds`, `token_expire_time` | Remaining life of the session token |
| `token_renewable`, `token_policies` | From the token lookup |
| `session_error` | Why there is no usable session: no token, unwrap refused, expired, or no permission to look itself up |

Never returns the token or its accessor.

### `keyholder_list`

No input. Output: `scope`, `entries` (each with `ref` and `version`), `dynamic` (each allowed dynamic path with a `use` hint, for example `credentials: ["aws:aws/creds/deploy"]`; listing never reads it), `temporary` (each value the user handed over with [`/kh`](#kh-a-secret-handed-over-in-the-chat) that has not expired, as `{"ref": "kh://<id>", "expires_in_seconds": N}`; names only, never values) and a `note` for the agent. `dynamic` and `temporary` are left out when empty. It walks the scope (up to 500 entries), reading each secret to learn its field names and discarding the values.

### `keyholder_run`

Input:

| Field | Type | Meaning |
| --- | --- | --- |
| `command` | string | Name of an allowed command. No path, no placeholder |
| `args` | list of strings | Arguments; may contain `{{vault://...}}`, `{{bao://...}}` and `{{kh://...}}` |
| `env` | map | Extra variables for the child; values may contain placeholders. Names `BAO_*`, `VAULT_*`, `KEYHOLDER_*` are refused |
| `files` | map | Variables that receive the **path** of a temporary file holding the value (mode 0600, deleted after the run), for tools that read a credential from a file; `{{file:VAR}}` in `args` or `env` is that path |
| `credentials` | list of strings | Cloud credentials set the way each CLI expects: `aws:<path>` or `gcp:<path>`. See [Dynamic credentials](#dynamic-credentials) |
| `stdin` | string | Text for the command's standard input; may contain placeholders. For programs that read a password there: `docker login --password-stdin`, `sudo -S`, `su`. End it with `\n` when the program reads a line |
| `askpass` | string or list | The answer for a program that asks for a password through a helper: ssh (a password or a key's passphrase), `sudo -A`, git. A string answers every question. A list answers by a word of the question, in any letter case: `[{"prompt":"Username","answer":"ci-bot"},{"prompt":"Password","answer":"{{vault://my-project/git/TOKEN}}"}]` |
| `prompts` | list | Answers for a program that asks on its terminal and nowhere else: `[{"prompt":"assword","answer":"{{vault://my-project/db/PASSWORD}}"}]`. The command runs on a terminal of its own; when its output shows the word in `prompt`, in any letter case, the answer is typed, followed by Enter. An answer with a placeholder is typed only after the program turned the terminal's echo off, as programs do before reading a password; otherwise the run ends and nothing is typed. A question that comes back after its answer ends the run too. stdout and stderr come back together, as `stdout`. Not with `stdin`. Linux, macOS and WSL |
| `ssh_keys` | list of strings | Private keys, as placeholders, loaded into an ssh-agent that Keyholder starts for this run and stops after it. ssh, scp, rsync and git over SSH use them through `SSH_AUTH_SOCK`; the key is never a file. A passphrase goes in `askpass`. Linux, macOS and WSL; needs `ssh-agent` and `ssh-add` |

Output:

| Field | Meaning |
| --- | --- |
| `exit_code` | The child's exit code |
| `stdout`, `stderr` | Up to 64 KiB each, with every known value replaced by `[hidden:<reference>]`: the value as it is and in base64, hexadecimal, URL encoding and as a JSON string. Known values are the ones this run resolved, the ones earlier runs of this server resolved, and the project's stored values, read once when the first run starts; so a value a command saved (`gh auth login`, `aws configure set`) is still hidden when a later run prints it. The output is masked first and cut after, so a value at the cut never shows in part |
| `refs_used` | References resolved in this run |
| `truncated` | Output went over 64 KiB |
| `timed_out` | The run hit `KEYHOLDER_TIMEOUT` |
| `notes` | What happened after the run, for example `revoked 1 dynamic credential lease(s) after the run` |

The command runs **without a shell**: `exec` with the argument list, and stdin from the null device unless `stdin` is given. With `askpass`, Keyholder sets `SSH_ASKPASS`, `SUDO_ASKPASS` and `GIT_ASKPASS` to a helper of the run that prints the answer; the [logins tutorial](tutorials/logins.md) shows each case with the real programs. When a run hits `KEYHOLDER_TIMEOUT`, the command and every process it started are stopped. Pipes, redirections and `$VAR` are not interpreted, and special characters inside a secret are never treated as code.

### Credential variables the server inherited

The command inherits the server's environment, except the vault's own variables and these, which hold a credential of a command-line tool: `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `AWS_SECURITY_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`, `GOOGLE_OAUTH_ACCESS_TOKEN`, `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE`, `CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE`. Keyholder does not know their values, so a tool that prints them (`gh auth token`, `aws configure export-credentials`) would show them; a run gets them only from its request, as references. Settings that are not secret, such as `AWS_REGION`, `AWS_PROFILE` or `GH_HOST`, pass.

### The machine's own logins

A tool also finds a login the person made on the machine, outside Keyholder: `gh auth login`, `~/.aws/credentials`, `gcloud auth login`. Those values are not in the vault and are not masked. To keep them from the agent, give the MCP server configuration directories of its own in the client's configuration:

| Tool | Variables |
| --- | --- |
| gh | `GH_CONFIG_DIR` |
| AWS CLI | `AWS_SHARED_CREDENTIALS_FILE`, `AWS_CONFIG_FILE` |
| gcloud | `CLOUDSDK_CONFIG` |

The [command-line tools tutorial](tutorials/clis.md) shows all three cases with gh, the AWS CLI and gcloud.

Errors (not allowed, out of scope, missing reference, access denied) come back as tool errors with a message the agent can act on, without URLs or vault response bodies.

## Logging in to the vault

A wrapped token (`BAO_WRAPPING_TOKEN`) or a plain one (`BAO_TOKEN`) is a session someone else opened. Keyholder can also open its own, with a login method of the vault. The first group of variables that is set decides the method:

| Variables | Method | Mount |
| --- | --- | --- |
| `BAO_ROLE_ID` and `BAO_SECRET_ID` | AppRole | `approle` |
| `BAO_ROLE_ID` and `BAO_WRAPPING_TOKEN` | AppRole, with the secret id wrapped: single use | `approle` |
| `BAO_USERNAME` and `BAO_PASSWORD` | userpass; LDAP with `BAO_AUTH_MOUNT=ldap` | `userpass` |
| `BAO_ROLE` and `BAO_JWT` or `BAO_JWT_FILE` | JWT; a Kubernetes service account with `BAO_AUTH_MOUNT=kubernetes` and `BAO_JWT_FILE` at the mounted token | `jwt` |
| `BAO_AUTH_METHOD=cert`, with `BAO_CLIENT_CERT` and `BAO_CLIENT_KEY` | TLS client certificate; `BAO_ROLE` names the certificate role, if any | `cert` |

`BAO_AUTH_MOUNT` names the auth mount when it is not the one in the table. The session lasts what the vault grants to that login. `BAO_SECRET_ID`, `BAO_PASSWORD` and `BAO_JWT` are removed from the server's environment at startup, like the token variables, and each has its `VAULT_` spelling. The [vault logins tutorial](tutorials/vault-logins.md) runs AppRole and userpass against a real OpenBao; the JWT, Kubernetes and certificate methods are covered by unit tests only.

## Providers

A provider is a store outside the vault that has a command-line tool: a password manager, the operating system's keychain, a cloud secret manager. You define it with one variable, `KEYHOLDER_PROVIDER_<NAME>`, whose value is the command that prints one entry, as a JSON list, with `{key}` where the entry's name goes:

```bash
KEYHOLDER_PROVIDER_PASS='["pass","show","{key}"]'
```

The agent then writes `{{ext://pass/work/github}}` wherever a placeholder goes. When the command runs, Keyholder starts `pass show work/github`, without a shell, and takes what it prints as the value, without the final line end. The agent chooses the entry, never the command. The value is masked in the output like any other.

- `#<number>` at the end of the reference takes that line of the output: `{{ext://pass/work/github#1}}` is the first line, where `pass` keeps the password.
- `#<name>` takes that field when the output is a JSON object: `{{ext://bw/db#password}}`.
- The provider's name is the variable's suffix in lower case. The entry's name follows the rules of a [reference](#references) path.
- The command runs with the environment of the server, so the tool finds its own session (`OP_SERVICE_ACCOUNT_TOKEN`, `BW_SESSION`, `GNUPGHOME`). It has 30 seconds, and what it writes to stderr is discarded.
- `keyholder_list` names the providers, not their entries: tell the agent which entry to use.
- Providers work without a vault: with no `BAO_*` set, `ext://` references still resolve, and `vault://`, `bao://` and `kh://` say that there is no session. `keyholder-mcp exec` accepts `ext://` references too.

To put a prefix in front of every entry, write it in the command: `["pass","show","my-project/{key}"]`.

| Store | The variable's value | Reference |
| --- | --- | --- |
| [pass](https://www.passwordstore.org/) | `["pass","show","{key}"]` | `{{ext://pass/work/github#1}}` |
| gopass | `["gopass","show","-o","{key}"]` | `{{ext://gopass/work/github}}` |
| 1Password | `["op","read","op://{key}"]` | `{{ext://op/Private/github/password}}` |
| Bitwarden | `["bw","get","password","{key}"]` | `{{ext://bw/github}}` |
| Bitwarden Secrets Manager | `["bws","secret","get","{key}"]` | `{{ext://bws/<secret id>#value}}` |
| macOS Keychain | `["security","find-generic-password","-w","-s","{key}"]` | `{{ext://keychain/github}}` |
| GNOME Keyring (Secret Service) | `["secret-tool","lookup","service","{key}"]` | `{{ext://keyring/github}}` |
| AWS Secrets Manager | `["aws","secretsmanager","get-secret-value","--secret-id","{key}","--query","SecretString","--output","text"]` | `{{ext://awssm/prod/db#password}}` |
| Google Secret Manager | `["gcloud","secrets","versions","access","latest","--secret","{key}"]` | `{{ext://gsm/api-token}}` |
| Azure Key Vault | `["az","keyvault","secret","show","--vault-name","my-vault","--name","{key}","--query","value","-o","tsv"]` | `{{ext://akv/api-token}}` |
| Doppler | `["doppler","secrets","get","{key}","--plain"]` | `{{ext://doppler/API_TOKEN}}` |
| Infisical | `["infisical","secrets","get","{key}","--plain"]` | `{{ext://infisical/API_TOKEN}}` |

The [providers tutorial](tutorials/providers.md) runs the `pass` line against the real tool. The other lines follow each tool's documentation and were not run in this project's CI.

## Dynamic credentials

With OpenBao's [AWS](https://github.com/openbao/openbao-plugins/tree/main/secrets/aws) and [Google Cloud](https://github.com/openbao/openbao-plugins/tree/main/secrets/gcp) secrets plugins, a command can run with a cloud credential created for that run only.

| `credentials` entry | Reads | Sets in the child |
| --- | --- | --- |
| `aws:<path>`, for example `aws:aws/creds/deploy` | `access_key`, `secret_key`, `session_token` | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, and `AWS_SESSION_TOKEN` when the credential type has one |
| `gcp:<path>`, for example `gcp:gcp/roleset/viewer/token` | `token` | `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE` (a temporary file for gcloud) and `GOOGLE_OAUTH_ACCESS_TOKEN` |

A preset also drops the inherited variables of that cloud (`AWS_*`; `CLOUDSDK_AUTH_*`, `GOOGLE_OAUTH_ACCESS_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`), so the fresh credential never mixes with a profile or token from the server's environment.

When the command ends, Keyholder revokes every lease the run created. What that does depends on the credential:

| Credential | After the run |
| --- | --- |
| AWS `iam_user` | Revoked: OpenBao deletes the IAM user and its key |
| AWS `assumed_role`, `federation_token`, `session_token` (STS) | Cannot be revoked; valid until the TTL of the role (AWS minimum is 15 minutes) |
| GCP roleset or account access token | Not leased by the plugin; valid until it expires (up to one hour) |

Prefer `iam_user` roles when the credential must die with the command. A lease that cannot be revoked is reported in `notes`. Full walkthrough: [Cloud credentials tutorial](tutorials/cloud.md).

Any other engine is used with a `bao://` reference to its path, once the path is in `KEYHOLDER_DYNAMIC`:

| Engine | Reference |
| --- | --- |
| TOTP: the one-time code of the moment | `{{bao://totp/code/my-app#code}}` |
| PKI: a certificate for a name | `{{bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate}}` and `#private_key` |
| Database: a user made for the run | `{{bao://database/creds/readonly#username}}` and `#password` |
| SSH: a signed public key | `{{bao://ssh/sign/deploy?public_key=<key>#signed_key}}` |

Parameters go after the path, as in a URL: `?name=value&name=value`. A value may have letters, digits and `_ . @ : / , * + -` as they are; any other character is written as `%XX` (`%20` for a space). Without parameters the path is read; with parameters Keyholder writes them to the path, which is how an engine is asked to make a secret. Within one run each path with its parameters is asked once, so a certificate and its key match. `KEYHOLDER_DYNAMIC` lists the path, without parameters; what the parameters may be is the role's business in the vault. The [engines tutorial](tutorials/engines.md) runs the TOTP and PKI lines against a real OpenBao, and the [database tutorial](tutorials/database.md) the database line against a real PostgreSQL; the SSH line was not run in this project's CI.

## Policy

The [example policy](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-project-read.hcl) grants exactly what the three tools need for one project:

| Path | Capabilities | Used by |
| --- | --- | --- |
| `secret/data/my-project/*` | read | `keyholder_run` (resolve), `keyholder_list` (field names) |
| `secret/metadata/my-project`, `.../*` | list, read | `keyholder_list` |
| `auth/token/lookup-self` | read | `keyholder_status` (already in OpenBao's `default` policy) |
| `cubbyhole/keyholder`, `.../*` | create, update, read, list, delete | Values handed over with [`/kh`](#kh-a-secret-handed-over-in-the-chat) (already in OpenBao's `default` policy) |

For dynamic credentials, add a second policy like [`deploy/policy-cloud.hcl`](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-cloud.hcl): `read` on each path in `KEYHOLDER_DYNAMIC` and `update` on `sys/leases/revoke`, which Keyholder uses to revoke after the run.

Without `lookup-self`, `keyholder_status` estimates the TTL from the unwrap response and says so in `session_error`.

OpenBao's `default` policy already lets a token use its own cubbyhole. Only a token created with `-no-default-policy` needs the cubbyhole paths of the example policy; without them `/kh` answers that the session token cannot use its cubbyhole.

## Audit trail

Each `keyholder_run` writes one line to the server's stderr, which MCP clients keep in their server logs:

```text
2026/10/13 22:35:40 audit cmd="curl" refs=[vault://my-project/dev/API_TOKEN] exit=0 dur=8ms status=ok
```

It records the command name, the references, the exit code, the duration and the result. Never values, never arguments.

Each value handed over with [`/kh`](#kh-a-secret-handed-over-in-the-chat) writes a line too, with the reference and its lifetime, never the value:

```text
2026/10/13 22:35:12 audit stash ref=kh://k7f3a9qd ttl=1h
```

The timestamps are UTC. OpenBao's own [audit devices](https://openbao.org/docs/audit/) record every read on the vault side.

## khcall

`khcall` is a minimal MCP client for debugging and for the tutorials:

```bash
khcall [-server keyholder-mcp] -tools
khcall [-server keyholder-mcp] <call> ['<json arguments>'] [<call> ...]
```

A call is a tool name, `+wait=<duration>` or `+typed=<line>`. All calls run in one session (one server, one unwrap). `+wait=7s` pauses between calls. `+typed=<line>` is the user typing a line in the chat: `khcall` runs the prompt hook (`keyholder-mcp stash --hook`) with that line, exactly as Claude Code does, and prints what the user's screen would show. `+typed=/kh pw-fake-typed-in-the-chat` hands a value over, and `kh://LAST` in the arguments of a later call stands for the reference that line was kept as. Exit status: 0 when every call succeeds, 1 when a tool reports an error, 2 on a usage or protocol error.

## `/kh`: a secret handed over in the chat

Sometimes the agent needs a secret that is not in the vault: a password you were just given, a one-off token. Pasted into the conversation, it goes to the model. `/kh` gives it to Keyholder instead, and the agent gets a reference.

In Claude Code, with the [prompt hook](clients.md#kh-hand-over-a-secret-from-the-chat) installed, type the value after `/kh`:

```text
/kh pw-fake-typed-in-the-chat
```

Quotes are optional: one matching pair of `"` or `'` around the value is removed, and the value may contain spaces. The hook, `keyholder-mcp stash --hook`, sees the line before the model does, hands the value to the running Keyholder server of that project and **blocks the prompt**, so the line never reaches the model. Your screen shows:

```text
Keyholder kept the value in the vault as {{kh://k7f3a9qd}} (expires in 1h). It was not sent to the model. Now tell the agent what to do with it, by that reference.
```

The spellings `/keyholder:kh ...` and `/mcp__keyholder__kh ...` are held back the same way. So is a line that was meant as `/kh` but typed or pasted differently: in upper case (`/KH`), with `:` or `=` in place of the space (`/kh:value`), with an invisible character before the slash, with the value on the next line, or with `/kh` at the start of a later line of the prompt.

| Point | Behavior |
| --- | --- |
| Where the value is kept | The session token's own **cubbyhole** in OpenBao, at `cubbyhole/keyholder/<id>`. A cubbyhole is storage private to one token: no other token, not even root, can read it, and OpenBao destroys it when the token expires or is revoked |
| For how long | `KEYHOLDER_TEMP_TTL`, default `1h`, and never longer than the session token |
| How many | At most 50 per session |
| What the agent sees | `keyholder_list` shows `{"ref": "kh://<id>", "expires_in_seconds": N}` under `temporary`: names only, never values |
| How the agent uses it | `{{kh://<id>}}` in `keyholder_run`, wherever `{{vault://...}}` works: `args`, `env` and `files`. The output is masked as `[hidden:kh://<id>]`, and the reference appears in `refs_used` and in the audit line |
| Scope | Not subject to `KEYHOLDER_SCOPE`: the value belongs to the session, not to a project path |
| `exec` | `keyholder-mcp exec` refuses `kh://`: it is a separate process, another session |

Once the time is up, `keyholder_run` answers `kh://<id>: this temporary value expired; the user must give it again with /kh`.

### `keyholder-mcp stash`

```bash
keyholder-mcp stash [--hook]
```

Without the flag, run it in a terminal, in the project directory. It reads the value from stdin, typed without echo on a terminal, hands it to the session and prints the reference:

```text
$ keyholder-mcp stash
Value (not shown):
{{kh://k7f3a9qd}} (expires in 1h)
```

This is the safest way: the value never touches the chat client. It works with any MCP client. The value is never read from an argument.

With `--hook` it is the prompt hook of the chat client: it reads the hook's JSON from stdin and answers with a block when the prompt is a `/kh` line. Any other prompt passes untouched.

### How the hook and the server find each other

The server listens on a Unix socket in a directory private to your user: `$XDG_RUNTIME_DIR/keyholder-mcp/`, or `kh-<uid>` under the temporary directory, with mode 0700. The socket is named after the project directory and the server's process id. The project directory is `CLAUDE_PROJECT_DIR`, which Claude Code gives to both its hooks and its MCP servers; without that variable it is the directory the process was started in. The peer must be the same OS user. If several Keyholder sessions are open for the same project, each one keeps the value under its own reference. With a client that does not set `CLAUDE_PROJECT_DIR`, run `keyholder-mcp stash` in the directory that client started the server in.

### A `/kh` line is never sent on

The hook fails closed. Once a line is a `/kh` line it is always blocked, even when no session could take the value:

```text
Keyholder could not keep the value: no Keyholder session is open for this project; start the agent with the keyholder MCP server and a valid token first. Nothing was sent to the model.
```

No MCP prompt is offered for this, on purpose: tested with Claude Code 2.1, the arguments of an MCP prompt are sent to the model.

### Limits

Verified by testing against Claude Code 2.1.336. The [security model](security.md#a-secret-typed-in-the-chat-kh) says what each one means.

1. **Linux, macOS and WSL only.** The hook and the server talk over a Unix socket. On native Windows the hook still blocks the line and says so; use WSL.
2. **Claude Code only, for the `/kh` line.** It needs a prompt hook that can block. With other clients, use `keyholder-mcp stash` in a terminal.
3. **The line is typed into the chat client.** The model does not get it, but the client itself and other prompt hooks installed on the machine receive the same line. If a memory or logging tool with its own `UserPromptSubmit` hook is installed, use `keyholder-mcp stash` in a terminal instead.
4. **The same limits as every reference.** The executed command receives the value, and masking covers the value and its common encodings, not every transformation.

Recorded in the [handover tutorial](tutorials/handover.md).

## `{{file:VAR}}`: a credential file as an argument

Some tools take a credential file where you point them, not from a variable: `ssh -i`, `curl --key`, `curl -K`, `psql` with a `PGPASSFILE`. Declare the file in `files` and use `{{file:VAR}}` wherever the tool expects its path, in `args` or in `env`:

```json
{"command": "curl",
 "args": ["-sS", "-K", "{{file:CFG}}", "https://api.example.com/health"],
 "files": {"CFG": "header = \"Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}\""}}
```

The file is mode 0600, holds the resolved value, exists only during the run and is deleted after it; the output comes back masked as usual. An unknown `VAR` is an error, and a file cannot itself contain `{{file:...}}`. Recorded in the [quickstart tutorial](tutorials/quickstart.md#4-a-credential-file-as-an-argument).

## `exec`: a service with secrets in its environment

For a long-running process on the host (an API server, a model server) that needs a key, `exec` replaces the `.env` file:

```bash
keyholder-mcp exec -e UPSTREAM_BEARER='{{vault://my-project/prod/API_KEY}}' -- ./server --port 8080
```

`UPSTREAM_BEARER` is whatever variable your service reads. The template is resolved from the vault when the process starts and goes to its environment only. Nothing is written to disk, nothing passes through an argument or a shell, and `BAO_*`, `VAULT_*`, `KEYHOLDER_*` never reach the child. Signals are forwarded; the exit code is the child's; `bao://` leases are revoked when it exits. The same `BAO_ADDR`, `BAO_WRAPPING_TOKEN` (or `BAO_TOKEN`), `KEYHOLDER_SCOPE` and `KEYHOLDER_DYNAMIC` apply. A `kh://` reference is refused: it belongs to the MCP session that received it, and `exec` is another process with another session.

Limits, stated plainly: the value lives in the process's memory and is readable by any process of the same OS user (for example through `/proc`). Passing it on to `docker run -e` puts it in `docker inspect`; run the service natively, or give the container the token file mechanism instead.
