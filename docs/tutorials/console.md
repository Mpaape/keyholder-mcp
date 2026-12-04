# Tutorial: the console

## Goal

At the end you will have done, from the [console](../console.md), what a person does at the vault: signed in with a user and password, with AppRole and with a token, kept and removed values in the project, and issued a session that an agent then used to call an API. You will also have seen that no page showed a password or a value typed into it.

Every command and output below comes from a real run against OpenBao, recorded in `demo/tutorials/console/expected/` and checked by `kh-tutorials check`. curl plays the browser: it opens the address the console printed and posts the same forms a person fills in. `browser>` is what was typed into a form, with secrets by their name, and `page>` is the message the next page showed.

## Run it

```bash
cargo run -p kh-tutorials -- run console
cargo run -p kh-tutorials -- check console
```

Source: [`tools/tutorials/src/tutorials/console.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/console.rs). Before the cases it enables the `userpass` and `approle` methods, creates the user `ana` and the role `deploy-bot` with the policy of [Sign in](../console.md#sign-in), and starts `keyholder-mcp console --port 18300 --no-browser`.

## 1. Sign in with a user and password

A wrong password is refused with the vault's answer; the right one signs in, and the page says where you are.

```text
--8<-- "demo/tutorials/console/expected/01-sign-in.txt"
```

## 2. Keep values

The page lists references, never values. The last command, outside the console, shows the value reached the vault.

```text
--8<-- "demo/tutorials/console/expected/02-secrets.txt"
```

## 3. Issue a session

The console writes the project's read policy and gives a wrapped token, with the configuration for the client. The console was started without `BAO_ADDR`, so its default address is `https://127.0.0.1:8200`; the configuration carries the address typed at sign-in. Then the person signs out, and only after that is the agent started: the session does not depend on the console's sign-in. The agent lists the project and calls the API with the value kept in step 2.

```text
--8<-- "demo/tutorials/console/expected/03-session.txt"
```

## 4. Sign in with AppRole and with a token

Signing out revokes the token of a login; a token you typed is left as it was. At the end, every page the console served in this run is searched for the passwords, the secret id and the values typed into it.

```text
--8<-- "demo/tutorials/console/expected/04-other-logins.txt"
```

LDAP signs in like a user and password, on the `ldap` method; it is not run here, because it needs a directory server.
