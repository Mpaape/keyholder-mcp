# Changelog

## 0.9.1 - 2026-12-05

### Fixed

- On Windows, the `set` prompt no longer shows what you type (console echo off, and back on after Ctrl-C).
- `setup` and `update` move a vault started by Keyholder 0.8.x to the pinned OpenBao at once, instead of at its next start: with no pid file, the vault is found by the command line that names its `bao.hcl`. The old binary is removed after every upgrade.

## 0.9.0 - 2026-12-05

### Added

- `keyholder-mcp update` installs the latest Keyholder release in place of the running one, checked against the release's `SHA256SUMS` (on Windows the old program moves aside, since a running one cannot be replaced), then runs `setup` to bring the vault's OpenBao to the version the new release pins.
- OpenBao is installed by Keyholder on Windows too (amd64 and arm64), as on Linux and macOS.
- OpenBao is versioned: each release pins one version with the SHA-256 of every archive written in the code, not read from the download site. Each version goes to `bin/<version>/` and `keyholder.json` records the one the vault runs. When a newer one is pinned, `setup` and `update` restart the vault with it at once (through the pid file the vault now writes) and remove the old binary; `set`, `ls` and `rm` install it for the next start; the MCP server never downloads. A vault never goes back to an older version. A vault made by 0.8.x moves to the managed layout on its own.
- `KEYHOLDER_BAO` names a `bao` of your own for a new personal vault; Keyholder never replaces it.
- CI makes a personal vault from nothing on Linux, macOS and Windows on every change: OpenBao downloaded, a value kept, the vault stopped and started again.
- A weekly workflow fails when OpenBao has a newer release than the pinned one, so the pin is bumped, re-checked by CI and shipped in a Keyholder release that `update` brings.

### Changed

- OpenBao 2.7.3 (security fixes), for the personal vault and every tutorial; a test fails when CI or the tutorials pin another version than the code.
- `setup` uses the pinned OpenBao, no longer whatever `bao` is on the PATH, and prints the version the vault runs.

## 0.8.1 - 2026-12-05

### Fixed

- A value kept while the MCP server runs is masked in the next runs too: the stored values the output must not show are read again every few seconds, not once per server.
- `setup` no longer deletes a vault's data when `keyholder.json` is missing: it stops and says to put the file back. `keyholder.json` is written to a new file and renamed over the old one, so a crash never leaves the unseal key half written.
- Something that holds the personal vault's port without answering makes a command fail in about 15 seconds, not hang for minutes. When 18200 is taken, `setup` picks a port just above it, outside the range the system gives to outgoing connections.
- When the personal vault cannot start, `keyholder_status` names it and says why, instead of the address and token of an unset vault.
- The agent's token for the personal vault is renewed while the server runs, so a session longer than 7 days keeps working; it expires 7 days after the server stops.
- Ctrl-C at the hidden prompt of `set` turns the terminal's echo back on.
- `setup` passes a custom `KEYHOLDER_HOME` to the clients it registers, and runs `claude.cmd` and `codex.cmd` on Windows.

### Changed

- With the personal vault, the agent is told to ask for a missing value with `keyholder-mcp set NAME`. With no vault configured, the error says to run `keyholder-mcp setup`.
- `set` and `rm` name the reference and say which characters a name takes; `--help` exits with success.
- README: the data folder per system, the default allowed commands, that the vault keeps running in the background, and that on Windows OpenBao is installed by hand.

## 0.8.0 - 2026-12-04

### Added

- A personal vault in one command. `keyholder-mcp setup` makes a real OpenBao on the machine (the `bao` on the PATH, or OpenBao 2.7.1 downloaded and checked against the release's checksums), with its data in `KEYHOLDER_HOME` (by default `~/.local/share/keyholder`), one unseal key, a token that manages only the `me` project and the root token revoked; it registers the server in Claude Code and Codex when they are installed. `keyholder-mcp set NAME` keeps a value (asked without echo, or read from a pipe, never an argument), `ls` lists the references, `rm` removes one, `allow` shows or extends the allowed commands.
- With `BAO_ADDR` unset and a personal vault set up, the MCP server, `exec` and the console use it with no other setting: they start the vault when it is not running, unseal it after a restart, and the server works with a token that only reads `me`. A default list of allowed commands (clients of services, no interpreter) applies when `KEYHOLDER_ALLOW` is unset.
- Personal vault tutorial (EN and pt-BR), run in CI: setup, two API keys kept, the agent using one masked with no vault settings, and a restart that asks nothing.

## 0.7.0 - 2026-12-04

### Changed

- A value stays masked for the whole session. Every value a run resolved, and the project's stored values (read once, when the first run starts), are hidden in the output of every later run, even one that names no reference. A command that saved a value from the vault (`gh auth login`, `aws configure set`) and a later run that prints it (`gh auth token`, `aws configure get`) now show a label, in the same session and after a restart.
- The credential variables of gh, the AWS CLI and gcloud in the server's own environment (`GH_TOKEN`, `GH_ENTERPRISE_TOKEN`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`, `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE` and a few more) are no longer passed to the command: Keyholder does not know their values, so `gh auth token` or `aws configure export-credentials` printed them unmasked. A run gets them from its request, as references.

### Added

- Command-line tools tutorial (EN and pt-BR), run in CI in a container with gh 2.106.1, AWS CLI 2.43.3, gcloud 594.0.1, moto, and fake GitHub and Google APIs: each tool with a credential from the vault; the commands that print it (`gh auth token`, `gh auth status --show-token`, `aws configure export-credentials`, `gcloud auth print-access-token`) masked; inherited variables not passed on; the machine's own logins shown as the limit, and kept away with configuration directories of the server's own; values saved by a command still masked later.

## 0.6.0 - 2026-12-04

### Added

- `keyholder-mcp console`: a page in your browser for what the person at the vault does. Sign in with a token, a user and password, LDAP or AppRole; keep and remove the project's values, listed by reference and never shown; issue the agent's session in one step (the project's read policy, an orphan token for the time you choose, so it outlives the console's sign-in, wrapped) with the configuration for Claude Code, Cursor and Codex filled in; and hand a value to a running agent, like `/kh`, from any client (Linux, macOS, WSL). It listens on 127.0.0.1 only, opens through an address with a key exchanged for a cookie of this run, refuses other host names and other origins, checks a token of this run on every form, and caches nothing. A token the console got by logging in is revoked at sign-out and when it stops; a token you typed is left as it was. Plain HTML forms, no script, English and Brazilian Portuguese.
- Console tutorial (EN and pt-BR), run in CI against OpenBao: sign in with a user and password (a wrong one refused), AppRole and a token; keep and remove values; issue a session, sign out, and an agent then uses it; and every page searched for the passwords and values typed into it.

## 0.5.0 - 2026-12-04

### Added

- `{{file:VAR}}` in `args` and `env` of `keyholder_run`: the path of the temporary file that `files` created for `VAR`, for tools that take a credential file as an argument (`ssh -i`, `curl --key`, `curl -K`). Unknown names are refused; a file cannot contain `{{file:...}}`. Quickstart tutorial case 4 records it.
- Themed vault UI: the browser tab is now Keyholder too. The proxy rewrites the page shell's title to `Keyholder` and its favicon to a new `kh/favicon.svg` (a filled mark tuned to read at 16px). Still cosmetic and same-origin. The sidebar, login heading and footer are drawn by OpenBao's Ember app in the browser, out of a proxy's reach, so those words stay OpenBao's.
- `/kh`: hand a secret to the agent from the chat without the model seeing it. In Claude Code the user types `/kh <value>`; the `UserPromptSubmit` hook `keyholder-mcp stash --hook` hands the value to the project's running Keyholder server and blocks the prompt, so the line never reaches the model. A `/kh` line is always blocked, even when no session could take the value.
- `kh://` references: the value is kept in the session token's own cubbyhole in OpenBao (`cubbyhole/keyholder/<id>`), private to that token and destroyed with it, for `KEYHOLDER_TEMP_TTL` (default `1h`), at most 50 per session. `keyholder_list` shows it under `temporary`, by name and remaining time; `{{kh://<id>}}` works in `keyholder_run` wherever `{{vault://...}}` does and is masked as `[hidden:kh://<id>]`. Not subject to `KEYHOLDER_SCOPE`; refused by `keyholder-mcp exec`. Audit line: `audit stash ref=kh://<id> ttl=1h`.
- `keyholder-mcp stash`, without the flag: reads the value in a terminal, without echo, and prints the reference; the value never touches the chat client.
- Limits of `/kh`: Linux, macOS and WSL only (a Unix socket); the `/kh` line needs Claude Code, other clients use `keyholder-mcp stash`; the chat client and other prompt hooks installed on the machine still receive the typed line.
- `deploy/policy-project-read.hcl`: the cubbyhole paths, needed only by a token created with `-no-default-policy`.
- Handing over a secret tutorial (EN and pt-BR), run in CI: the value given and used by reference, its expiry, another session refused, other lines untouched. `khcall` gains `+typed=<line>`, which runs the prompt hook with that line as the chat client does.

- Database tutorial (EN and pt-BR), run in CI against a real PostgreSQL in a container: psql with a stored password, and a database user that OpenBao makes for one run and drops when Keyholder revokes the lease.
- HashiCorp Vault tutorial (EN and pt-BR), run in CI against the official image of Vault 2.2.2: a stored secret, a value handed over with `/kh`, and a PKI certificate with its lease revoked. Nothing changes in the configuration.
- Dynamic references take parameters, as in a URL: `{{bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate}}`. With parameters the path is written to, which is how an engine is asked to make a secret (a certificate, a signed SSH key); the fields of one path and parameters come from the same answer. `keyholder_list` suggests the reference for one-time codes, certificates and database credentials. The engines tutorial (EN and pt-BR) runs a TOTP code and a PKI certificate in CI against a real OpenBao.
- Logging in to the vault: besides a ready token, the session can be opened by AppRole (`BAO_ROLE_ID` with `BAO_SECRET_ID`, or with the secret id wrapped in `BAO_WRAPPING_TOKEN`), by a user and a password (`BAO_USERNAME`, `BAO_PASSWORD`; LDAP on its mount), by a JWT or a Kubernetes service account (`BAO_ROLE` with `BAO_JWT` or `BAO_JWT_FILE`) and by a TLS client certificate (`BAO_AUTH_METHOD=cert`). `BAO_AUTH_MOUNT` names a mount that is not the method's default. The vault logins tutorial (EN and pt-BR) runs AppRole and userpass in CI against a real OpenBao; the other methods are covered by unit tests.
- Providers: a password manager or another store with a command-line tool as the source of a secret, with or without a vault. `KEYHOLDER_PROVIDER_<NAME>` holds the command that prints one entry, as a JSON list with `{key}`, and the agent writes `{{ext://<name>/<entry>}}`; `#<number>` takes a line of the output and `#<name>` a field of a JSON entry. `keyholder_list` names the providers; `keyholder-mcp exec` accepts `ext://` too. With no vault session, `ext://` references still work. The providers tutorial (EN and pt-BR) runs it in CI against the real `pass`; the configuration page gives the lines for 1Password, Bitwarden, the macOS Keychain, GNOME Keyring and the cloud secret managers.
- `keyholder_run` hands a password to programs that ask for it instead of taking it as an argument:
    - `stdin`: text for the command's standard input (`docker login --password-stdin`, `sudo -S`, `su`);
    - `askpass`: the answer for a program that asks through a helper (ssh with a password or a key's passphrase, `sudo -A`, git). Keyholder is the helper for the length of the run. A list answers by a word of the question, for git over HTTPS (user, then password);
    - `ssh_keys`: private keys loaded into an ssh-agent started for the run and stopped after it, so ssh, scp, rsync and git over SSH use a key that is never a file. Linux, macOS and WSL;
    - `prompts`: answers for a program that asks on its terminal and nowhere else. The command runs on a terminal of its own and the answer is typed when the question appears, and only after the program turned echo off. Linux, macOS and WSL.
- Logins tutorial (EN and pt-BR), run in CI against the real programs in a container: ssh by password and by key (plain and locked by a passphrase), sudo by askpass and by standard input, su, git over SSH, HTTP Basic, and ssh asking on a terminal.
- Masking also hides a value in base64 (alone or inside a longer text, as in an HTTP Basic header), hexadecimal, URL encoding and as a JSON string, and each line of a value of several lines, such as a private key. The masking tutorial shows base64 masked and a transformation that still escapes.

### Changed

- Rewritten in Rust. Same tools and the same variables. The tutorials that existed kept their recorded outputs byte for byte, except the masking tutorial (base64 is masked now, and its note named a Go package) and the message for a vault certificate that is not trusted, which now reads `cannot reach the vault at <addr>: its certificate is not trusted; set BAO_CACERT to the CA certificate that signed the vault's certificate`. No Go or Python source is left.
- MCP through `rmcp`, the official Rust SDK. The vault through OpenBao's HTTP API, called directly with `reqwest` over `rustls`.
- Release binaries: the same six platforms and archive names. The Linux binaries need glibc 2.35 or later (Ubuntu 22.04+, Debian 12+); they are no longer fully static.
- The vault client reads `BAO_ADDR`, `BAO_TOKEN`, `BAO_WRAPPING_TOKEN`, `BAO_NAMESPACE`, `BAO_CACERT`, `BAO_CAPATH`, `BAO_CLIENT_CERT`, `BAO_CLIENT_KEY`, `BAO_SKIP_VERIFY` and `BAO_CLIENT_TIMEOUT`, each with its `VAULT_` spelling as a fallback. Other variables of the `bao` CLI (for example `BAO_TLS_SERVER_NAME`, `BAO_MAX_RETRIES`) are not read.
- Durations (`KEYHOLDER_TIMEOUT`, `KEYHOLDER_TEMP_TTL`) are a number with a unit, `ms`, `s`, `m` or `h`, which may be combined: `30s`, `2m`, `1h30m`.
- CI check names: `test (ubuntu-latest)`, `test (windows-latest)` and `test (macos-latest)` (were `go test (...)`). The job runs `cargo fmt --check`, Clippy with warnings as errors, `cargo test` and `cargo build`.
- `release.yml` builds each platform on a runner of that system and fails when the version in `Cargo.toml` differs from the release version. The actions the workflows use are pinned to a commit.
- The attribution guard is a Rust tool, `tools/attribution-guard/`, in place of `scripts/attribution/guard.py`.
- The documentation site is built by `kh-site` (`tools/site/`), a generator of the project's own, in place of MkDocs in a container: `cargo run -p kh-site -- build`. Same pages and addresses, in English and Brazilian Portuguese, in the black-and-white look of the vault theme. The build fails on a link to a page or a heading that does not exist. The home page's demonstration is drawn from the recorded quickstart run, and the version shown comes from `Cargo.toml`. With this no shell script and no Python is left in the repository.
- `kh-site` also draws what the project is shown with elsewhere, from the recorded quickstart run: an animated terminal for the README, a card for link previews (SVG and PNG) and a deck of eight slides in English and Brazilian Portuguese, at `deck/`.
- The executable tutorials are Rust: `kh-tutorials` (`tools/tutorials/`) replaces `demo/tutorials/lib.sh` and every `run.sh`. `cargo run -p kh-tutorials -- test all` runs and checks them; `accept <name>` records a new output. The recorded outputs did not change. The local API the tutorials call and the certificates of the persistent vault tutorial are made by the tool itself, so `python3` (except as the interpreter the masking tutorial allows on purpose) and `openssl` are no longer needed.
- The git `commit-msg` hook and the Claude Code hook are the attribution guard itself (`attribution-guard commit-msg`, `attribution-guard claude-hook`), in place of two shell scripts. Its patterns moved to `tools/attribution-guard/patterns.txt` and are compiled in; the GitHub side is behind the `github` feature.
- `unwrap`, `expect` and `panic!` outside tests are denied for every crate of the workspace (`[workspace.lints]`), not only for the library.
- The AurumCode gate no longer runs the `govet` scanner, which was for Go only. Clippy runs in the `test` job, with warnings as errors, before the gate. The `analysis/hardcoded-secret` exception covered the Go vault client and is gone with that file; the Rust code needs none.

### Fixed

- A value at the 64 KiB cut of the output could come back in part, unmasked: the output is now masked first and cut after.
- A `/kh` line typed or pasted differently reached the model: `/KH`, `/kh:value`, `/kh=value`, an invisible character before the slash, the value on the next line, or `/kh` at the start of a later line are now held back too, and so is a `/kh` line inside hook input that cannot be parsed.
- A run that hit `KEYHOLDER_TIMEOUT` stopped the command but left the processes it had started: the command now runs in a process group of its own and the whole group is stopped.
- Themed vault UI: `nginx.conf` claimed the upstream could be set with `OPENBAO_ADDR` at build time, which it could not. The comment now points to the `upstream` line to edit, matching the README.

## 0.4.1 - 2026-10-15

### Changed

- The AurumCode gate runs on AurumCode v2.1.0 (was v2.0.0): the model has the final say on static findings, large policies and diffs no longer stop the review, and the v2.0.0 limits met in adoption are fixed ([Mpaape/AurumCode#179](https://github.com/Mpaape/AurumCode/issues/179)).

## 0.4.0 - 2026-10-15

### Added

- `keyholder-mcp exec -e NAME='{{vault://path/KEY}}' -- command [args]`: launches a long-running process (a service on the host) with its secrets resolved from the vault at start and placed only in that process's environment. No `.env` file, no argument, no shell; `BAO_*`, `VAULT_*` and `KEYHOLDER_*` never reach the child; signals are forwarded and the exit code is the child's; dynamic leases are revoked on exit. Covers the host-service case: the key is not on disk and not in the agent's reach. Limit: visible to processes of the same OS user; passing it on to `docker run -e` puts it in `docker inspect`.
- `deploy/ui-theme/`: a reverse proxy (nginx) that serves OpenBao's web UI with a Keyholder theme — black-and-white, line-based, the Keyholder mark in place of the OpenBao logo. Cosmetic only: it injects one same-origin stylesheet and serves the logo under `/kh/`, respects OpenBao's Content-Security-Policy, and changes no behaviour. `docker compose -f deploy/ui-theme/compose.yml up`.
- Themed vault UI: hairline cards and inputs, monospace section labels, 2px black tab indicator.

## 0.3.0 - 2026-10-14

### Added

- Persistent vault guide (EN and pt-BR): one OpenBao node with Raft storage and TLS on localhost, initialized once, unsealed by hand with 2 of 3 keys, the root token revoked after setup, an administrator login, restarts and backups.
- `deploy/server.hcl` (server config) and `deploy/policy-admin.hcl` (administrator policy).
- Persistent vault tutorial, run in CI against `deploy/server.hcl`: init, unseal, setup without the root token, Keyholder over TLS, a restart that seals the vault, snapshot backup.
- Temporary access tutorial, case 4: token expiry revokes the leases the token created.

### Fixed

- A sealed vault was reported as a used or expired wrapped token. The session error now says the vault is sealed, that it must be unsealed and the server restarted, and that the wrapped token was not used.
- A vault certificate that is not trusted was also blamed on the token, and the message carried the request URL. It now reads `cannot reach the vault at <addr>` and points to `BAO_CACERT`.
- `keyholder_status` without a session reported an empty address and `initialized: false`. It now reads the vault's state from the unauthenticated `sys/health`.

### Verified

- Real MCP clients end to end with the v0.2.0 release binary: Claude Code and Codex (spec AC-08 met, by hand).
- Token expiry revokes the leases the token created (spec section 7, was "to verify").

### Changed

- Open decision 1 (how to unseal) is decided: manual Shamir for the one-person vault; auto unseal documented as an option, not tested.
- MCP clients page: `codex exec` needs `default_tools_approval_mode = "approve"` for the server's tools.
- Two branches only: `dev` takes every change, `main` changes only through a pull request from `dev`. Rulesets versioned in `.github/rulesets/`; CI and the docs build also run on `dev`.
- The no-AI-attribution guard is the maintainer's own: `attribution.yml` acts only on the repository owner's pull requests, issues and comments and is not a required check or a contribution rule.
- AurumCode publishes its report as a pull request comment (`publication: comments`) instead of a formal review, so the bot never approves a pull request; its verdict is only the `aurumcode/policy-gate` status.
- The AurumCode gate is a stage of `ci.yml`: it runs on a pull request only after `test` and `tutorials` pass. `aurumcode.yml` is removed.

## 0.2.0 - 2026-10-14

### Added

- Dynamic secrets: `{{bao://path#field}}` reads an OpenBao path when the command runs, once per run, and every lease it created is revoked when the command ends. Paths must be listed in `KEYHOLDER_DYNAMIC`.
- `credentials` in `keyholder_run`: `aws:<path>` sets `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`; `gcp:<path>` gives gcloud an access token file. Inherited variables of that cloud are dropped.
- `files` in `keyholder_run`: a variable receives the path of a temporary 0600 file holding the value, deleted after the run.
- `notes` in the run result, and the dynamic paths in `keyholder_list`.
- Cloud credentials tutorial (EN and pt-BR): OpenBao's real AWS plugin against a local AWS emulator (moto), and gcloud with a token file; run in CI.
- Example policy `deploy/policy-cloud.hcl`.

## 0.1.0 - 2026-10-14

### Added

- Documentation home built around one recorded request seen by the API and by the agent.
- "How it compares" page (EN and pt-BR) against mcp-vault, openbao-mcp and vault-mcp-server, with sources; linked from the README and the security model.
- Documentation site (MkDocs Material, published to GitHub Pages) in English, with a Portuguese version: getting started, MCP clients, configuration, Windows and WSL, architecture, security model, specification, development and code review.
- Executable tutorials under `demo/tutorials/` (quickstart, temporary access, guardrails, masking), run against a real OpenBao dev server; CI fails when an output drifts from `expected/`.
- `khcall`, a minimal MCP client for debugging and for the tutorials.
- `README.pt-BR.md`, `CONTRIBUTING.md`.
- `.mcp.json` with the AurumCode gate (`aurumcode mcp`) for Claude Code.
- Release workflow: `keyholder-mcp` and `khcall` for Linux, macOS and Windows (amd64, arm64) with `SHA256SUMS`, on each version tag.
- `go.sum` committed; CI runs `go mod verify`, and the AurumCode review runs `go vet`.
- No-AI-attribution guard: `.githooks/commit-msg`, a Claude Code hook and the `attribution.yml` workflow, sharing `scripts/attribution/patterns.txt`.
- CI with `gofmt`, `go vet`, `go test` and `go build` on Linux, Windows and macOS.
- MCP server in Go with `keyholder_status`, `keyholder_list` and `keyholder_run`.
- Runner with `{{vault://...}}` placeholders resolved only at execution time, without a shell, with masked output and time and output limits.
- Single-use wrapped token via `BAO_WRAPPING_TOKEN`; `BAO_*`, `VAULT_*` and `KEYHOLDER_*` kept out of the child process.
- Audit line per run on stderr: command, references, exit code, duration; never values.
- Example OpenBao policy in `deploy/policy-project-read.hcl`.
- Pull request review with AurumCode: `security`, `review` and `solid` rules; gitleaks and Semgrep.
- MIT license.

### Changed

- English is now the primary language of the repository: code, messages, rules and docs. Portuguese is secondary.
- Tools renamed: `keyholder_listar` → `keyholder_list`, `keyholder_executar` → `keyholder_run`.
- Masked values now read `[hidden:<ref>]`.
- AurumCode skill `seguranca` renamed to `security`; policy file renamed to `policy-project-read.hcl`.
- Review rule headings carry only the id (`security#sec-001`), so the rule catalog fits AurumCode's 512-token budget ([Mpaape/AurumCode#179](https://github.com/Mpaape/AurumCode/issues/179)).

### Fixed

- The AurumCode review was canceled by a concurrency deadlock with the reusable workflow's own group.
- The SARIF upload is skipped, instead of failing, when the review wrote no SARIF.
