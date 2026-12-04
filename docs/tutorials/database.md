# Tutorial: database passwords

## Goal

At the end the agent will have queried a real PostgreSQL twice without seeing a password: first with one you stored, then with a database user that OpenBao made for that run and dropped after it.

Every command and output below comes from a real run, recorded in `demo/tutorials/database/expected/` and checked by `kh-tutorials check`.

## Run it

The tutorial needs a PostgreSQL server, so it runs in a container: `kh-tutorials` builds the image, starts it and runs the cases inside. You need Docker besides `cargo` and `bao`.

```bash
cargo run -p kh-tutorials -- run database
cargo run -p kh-tutorials -- check database
```

Source, with the image's Dockerfile: [`tools/tutorials/src/tutorials/database.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/database.rs). Every password is fake.

## 1. A stored password

psql reads the password from `PGPASSWORD`, so the placeholder goes in `env`. MySQL takes it the same way in `MYSQL_PWD`, or from an option file given with `files`.

```text
--8<-- "demo/tutorials/database/expected/01-stored.txt"
```

## 2. A user made for the run

OpenBao's database engine holds the administrator's login and creates a user when asked. The agent references the engine's path for the user name and the password; both come from the same answer. psql prints who it is logged in as: the user of this run, shown by its reference. When psql exits, Keyholder revokes the lease and OpenBao drops the user, which the count before and after shows.

```text
--8<-- "demo/tutorials/database/expected/02-per-run.txt"
```

The session's policy needs `read` on `database/creds/readonly` and `update` on `sys/leases/revoke`; without the second the user lives until its TTL, and the run says so in `notes`.
