# Tutorials

Every tutorial is **executable**. Each one is a Rust module in `tools/tutorials/src/tutorials/`, run by `kh-tutorials`: every case writes the real output of the last run to `demo/tutorials/<tutorial>/out/`, and `kh-tutorials check` compares `out/` with `expected/`. The outputs on these pages are included straight from `expected/` when the site is built, so they cannot drift from what the code does. CI runs every tutorial and the check on each change.

Values that change between runs are shown by their shape: `<timestamp>`, `<duration>`, `<ttl>`, `<time>`, `<id>`, `<seconds>`, and `<wrapped token>` for the token that is never printed.

| Tutorial | Cases |
| --- | --- |
| [A personal vault in one command](personal.md) | 1. `setup` makes the vault; 2. `set` keeps two API keys, `ls` lists them; 3. the agent uses one with no vault settings, masked; 4. after a restart the vault starts and unseals by itself |
| [Quickstart](quickstart.md) | 1. the human stores a secret and a policy; 2. the agent sees the tools, the session and the names; 3. the agent calls an API with the token, masked; 4. a credential file as an argument, via `{{file:VAR}}` |
| [The console](console.md) | 1. sign in with a user and password, a wrong one refused; 2. keep and remove values, listed by reference; 3. issue a session, sign out, and an agent then uses the session; 4. sign in with AppRole and a token, and no page shows a value |
| [Temporary access](access.md) | 1. a wrapped token opens one session, reusing it fails; 2. a 5-second token expires mid-session; 3. without a token the server explains and refuses; 4. expiry revokes the leases the token created |
| [Guardrails](guardrails.md) | 1. only the project scope, even with a broad policy; 2. commands outside the list, with a path or a placeholder; 3. reserved variables; 4. the vault token never reaches the child |
| [Masking and its limit](masking.md) | 1. a reflected value is masked; 2. the value in base64 is masked too; 3. LIMIT: an allowed interpreter transforms the value and escapes the mask |
| [Logins](logins.md) | 1. ssh asks for a password, answered through askpass; 2. a private key in an ssh-agent that lives for one run; 3. sudo, by askpass and by standard input; 4. su; 5. git over SSH; 6. HTTP Basic, masked in base64; 7. a program that asks only on its terminal |
| [Handing over a secret](handover.md) | 1. the user types `/kh <value>`, the agent lists it and uses it by reference; 2. the value expires after `KEYHOLDER_TEMP_TTL`; 3. another session cannot list or use it; 4. other lines pass untouched, and a `/kh` line is stopped even when it cannot be kept |
| [A password manager as the store](providers.md) | 1. an entry of `pass` used by name, with no vault; 2. a field of a JSON entry; 3. an entry or a provider that does not exist |
| [Logging in to the vault](vault-logins.md) | 1. a session opened by AppRole; 2. AppRole with a wrapped secret id, single use; 3. a user and a password, and a wrong password refused |
| [Secrets made when they are used](engines.md) | 1. a one-time code (TOTP) used by reference; 2. a certificate issued for the name the agent asks, with its lease revoked after the run |
| [Database passwords](database.md) | Against a real PostgreSQL: 1. psql with a stored password; 2. a database user made for one run and dropped after it |
| [HashiCorp Vault as the vault](hashicorp-vault.md) | Against a real HashiCorp Vault: 1. a stored secret; 2. a value handed over with `/kh`; 3. a certificate made for one run |
| [gh, the AWS CLI and gcloud](clis.md) | 1–3. each tool with a credential from the vault, and the commands that print it, masked; 4. inherited variables not passed on, the machine's own logins as the limit, and how to keep them away; 5. a value a command saved stays masked later |
| [Cloud credentials](cloud.md) | 1. the human enables the AWS engine; 2. the agent sees the dynamic path; 3. the AWS CLI runs with a credential made for the run and revoked after it; 4. unlisted paths are refused; 5. gcloud gets its token from a temporary file |
| [Persistent vault](server.md) | 1. initialize once, unseal with 2 of 3 keys; 2. set up, then revoke the root token; 3. Keyholder over TLS, and refused without the CA; 4. a restart seals the vault, the wrapped token survives; 5. snapshot backup |

## Running them

You need `cargo`, `bao` (OpenBao CLI) and `curl`. The engines tutorial also needs `openssl`. The masking tutorial also needs `python3`, the interpreter it allows on purpose to show the limit; the logins, providers, database, command-line tools and HashiCorp Vault tutorials need Docker (a container with accounts and an SSH server; one with a password store; one with PostgreSQL; one with gh, the AWS CLI and gcloud; the official Vault image); and the cloud tutorial needs `aws`, `gcloud`, [moto](https://github.com/getmoto/moto) and the OpenBao AWS plugin (see its page). The local API the tutorials call and the certificates of the persistent vault tutorial are made by `kh-tutorials` itself. Nothing touches a real vault: each run starts its own OpenBao on `127.0.0.1:18200` (a dev server in memory, or for the persistent vault a server whose data lives in a temporary directory), with fake secrets, and stops it on exit.

```bash
cargo run -p kh-tutorials -- list                      # the tutorials
cargo run -p kh-tutorials -- run quickstart            # every case; writes out/
cargo run -p kh-tutorials -- check quickstart          # compares out/ with expected/
cargo run -p kh-tutorials -- run quickstart 03-run     # a single case
cargo run -p kh-tutorials -- test all                  # run and check every tutorial
```

`KH_BIN_DIR=<dir>` uses prebuilt `keyholder-mcp` and `khcall` instead of building them.
