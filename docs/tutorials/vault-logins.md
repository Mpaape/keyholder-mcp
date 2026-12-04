# Tutorial: logging in to the vault

## Goal

A wrapped token is one way to give Keyholder its session. At the end you will have opened a session with two login methods instead: AppRole, with the secret id as it is and wrapped, and a user with a password.

Every command and output below comes from a real run against OpenBao, recorded in `demo/tutorials/vault-logins/expected/` and checked by `kh-tutorials check`.

## Run it

```bash
cargo run -p kh-tutorials -- run vault-logins
cargo run -p kh-tutorials -- check vault-logins
```

Source: [`tools/tutorials/src/tutorials/vault_logins.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/vault_logins.rs).

## 1. AppRole

A role has an id, which is an identifier, and secret ids, which are credentials with a lifetime of their own. Keyholder logs in with both and gets a session token with the role's policies and TTL.

```text
--8<-- "demo/tutorials/vault-logins/expected/01-approle.txt"
```

## 2. AppRole with a wrapped secret id

The secret id can travel wrapped, like a token: single use, short TTL. Give it in `BAO_WRAPPING_TOKEN` together with `BAO_ROLE_ID`. A second use fails, which is how an interception shows.

```text
--8<-- "demo/tutorials/vault-logins/expected/02-approle-wrapped.txt"
```

## 3. A user and a password

`BAO_USERNAME` and `BAO_PASSWORD` log in through the `userpass` method. With `BAO_AUTH_MOUNT=ldap` the same two variables log in through LDAP. A wrong password is refused by name, and the password is in no message.

```text
--8<-- "demo/tutorials/vault-logins/expected/03-userpass.txt"
```

## The other methods

A JWT role (`BAO_ROLE` with `BAO_JWT` or `BAO_JWT_FILE`), a Kubernetes service account (the same, with `BAO_AUTH_MOUNT=kubernetes`) and a TLS client certificate (`BAO_AUTH_METHOD=cert`) make the same kind of login call. They are covered by the unit tests against a fake vault, not by a run against a real identity provider. All the variables are in [Configuration](../configuration.md#logging-in-to-the-vault).
