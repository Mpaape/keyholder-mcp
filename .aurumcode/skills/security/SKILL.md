---
name: security
version: 2
paths: ["**"]
---
Security rules of Keyholder MCP. Each section is a rule the gate can cite.

## SEC-001
severity: error
**A secret value never goes back to the agent.** No MCP tool result, structured content, error message or tool description may contain a resolved reference value, the vault token or the wrapped token. Only `vault://`, `bao://` and `kh://` names, status and masked output.

## SEC-002
severity: error
**A secret never goes to a log, an error or a file.** Logs (including the audit line), error messages (`Display` and `Debug`), panics and temporary files must not include resolved values, expanded arguments, the child's environment or the token. The audit line records command, references, exit code and duration.

## SEC-003
severity: error
**Execution without a shell.** Commands run with `tokio::process::Command::new(path).args(args)` and arguments as a list. Building a command by concatenation, calling `sh -c`, `bash -c`, `cmd /c`, `powershell -Command`, or interpreting an argument's text is forbidden.

## SEC-004
severity: error
**Command allow list.** Every command must pass `Runner::allow` before `look_path`. The name may not contain a path separator or a placeholder. Changes that loosen this check, or that allow interpreters by default (`sh`, `bash`, `python`, `node`, `env`), block the merge.

## SEC-005
severity: error
**The vault token stays out of the child process.** The child's environment goes through `filter_env`, which removes `BAO_*`, `VAULT_*` and `KEYHOLDER_*`, and a request may not set variables with those prefixes. `main` removes the token variables (`bao::TOKEN_VARS`) from the process before any thread starts.

## SEC-006
severity: error
**Project scope.** Every resolved `vault://` reference must pass `Ref::in_scope` with the configured scope, and every `bao://` path must be listed in `KEYHOLDER_DYNAMIC`. A direct KV read that bypasses the runner or the scope blocks the merge.

## SEC-007
severity: error
**Reference validation.** `refs::parse` rejects empty segments, `.`, `..` and characters outside `[A-Za-z0-9_.@-]`. A change to this validation needs a test that covers path traversal.

## SEC-008
severity: error
**Masking covers all output.** stdout, stderr and execution error messages go through `mask::Masker` with every value resolved in that run before they reach the agent.

## SEC-009
severity: error
**Token in memory only.** The unwrapped token is never written to disk, a cache, a config file or an environment variable. Prefer `BAO_WRAPPING_TOKEN`, single use, over `BAO_TOKEN`.

## SEC-010
severity: error
**TLS and vault address.** Do not turn off TLS verification in code (`tls_danger_accept_invalid_certs`, forcing `BAO_SKIP_VERIFY`). TLS settings come from the environment, as with the `bao` CLI.

## SEC-011
**Bounded output and time.** Every run has a timeout and an output cap (`Runner::timeout`, `Runner::max_output`). Removing or raising them without bound lets a command hang the MCP server.

## SEC-012
**New dependencies are justified.** A new dependency in `Cargo.toml` needs a reason in the PR, with `default-features = false` and only the features used. Prefer the standard library and the official MCP SDK (`rmcp`).

## SEC-013
severity: error
**Public repository: nothing internal.** The repository is public. An added line does not name a company, an internal domain or host, a private repository or a real vault address. Examples use `example.com`, `localhost` or `127.0.0.1`.

## SEC-014
severity: error
**Examples and tests use fake values only.** Documentation, example policies, tutorials and tests use obviously fake values (`tok-fake-not-a-real-secret`, `root-dev`). Never a real token, key or credential URL, not even a fragment.

## SEC-015
severity: error
**A value typed in the chat never reaches the model.** Once a prompt is a `/kh` line, the hook (`stash::hook`) blocks it whatever happens next: a failure to keep the value must not let the line through. The hook's answer, the audit line and every error carry the `kh://` reference, never the value. The value travels only over the Unix socket in a directory private to the user (`inbox`), to a peer of the same user, and is stored only in the session token's cubbyhole.
