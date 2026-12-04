# Tutorial: temporary access

## Goal

At the end you will see that a wrapped token works once, that a session ends when its token expires, that the server fails predictably without a token, and that when a token expires, OpenBao revokes everything it created.

Every command and output below comes from a real run, recorded in `demo/tutorials/access/expected/` and checked by `kh-tutorials check`.

## Run it

```bash
cargo run -p kh-tutorials -- run access
cargo run -p kh-tutorials -- check access
```

Source: [`tools/tutorials/src/tutorials/access.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/access.rs).

## 1. A wrapped token opens one session

The first server unwraps the token. The second start with the same value fails: the vault refuses to unwrap it again. A wrapped token that leaks after use is worthless, and a token that was intercepted before use shows up as this failure.

```text
--8<-- "demo/tutorials/access/expected/01-single-use.txt"
```

## 2. A 5-second token expires mid-session

One session: the first call works, `+wait=7s` pauses, then `keyholder_status` reports the expiry and the next call is refused with a message that tells the agent what to do.

```text
--8<-- "demo/tutorials/access/expected/02-expiry.txt"
```

## 3. No token

The server still starts, so the agent can call `keyholder_status` and learn why nothing works. The other tools refuse.

```text
--8<-- "demo/tutorials/access/expected/03-no-token.txt"
```

## 4. Expiry revokes what the token created

Keyholder revokes the leases of a run when the command ends. If that cleanup never happens, because the server was killed or the machine went down, the token's own expiry still takes them away. Here a 5-second token issues a certificate whose lease would last 1 hour; when the token expires, the lease is gone with it. The certificate comes from OpenBao's PKI engine, so the case needs no external service.

```text
--8<-- "demo/tutorials/access/expected/04-lease-expiry.txt"
```
