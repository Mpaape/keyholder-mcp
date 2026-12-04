# Tutorial: a password manager as the store

## Goal

You already keep passwords in a password manager. At the end the agent will have used two of its entries by reference, with one line of configuration and no vault running.

Every command and output below comes from a real run, recorded in `demo/tutorials/providers/expected/` and checked by `kh-tutorials check`. The password manager is the real [`pass`](https://www.passwordstore.org/), the standard Unix password store on top of GnuPG.

## Run it

The tutorial needs a GnuPG key and a password store of its own, so it runs in a container. You need Docker besides `cargo` and `bao`.

```bash
cargo run -p kh-tutorials -- run providers
cargo run -p kh-tutorials -- check providers
```

Source, with the image's Dockerfile: [`tools/tutorials/src/tutorials/providers.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/providers.rs). Every value is fake.

## 1. An entry, by name

A provider is one variable: its name, and the command that prints an entry, with `{key}` where the entry's name goes. The agent writes `{{ext://pass/work/api}}`; Keyholder runs `pass show work/api`, without a shell, when the command runs. `#1` takes the first line of the entry, which is where `pass` keeps the password.

`keyholder_list` names the provider, not its entries: you tell the agent which entry to use.

```text
--8<-- "demo/tutorials/providers/expected/01-entry.txt"
```

## 2. A field of a JSON entry

Many tools print an entry as a JSON object. `#field` picks one field, so the user name and the password can come from the same entry.

```text
--8<-- "demo/tutorials/providers/expected/02-field.txt"
```

## 3. What does not exist

An entry the store does not have, a provider nobody defined, and a `vault://` reference with no vault: each is refused by name, and nothing the tool printed reaches the agent.

```text
--8<-- "demo/tutorials/providers/expected/03-missing.txt"
```

## Other stores

The same line works for any store with a command-line tool: see [Providers](../configuration.md#providers) for 1Password, Bitwarden, the macOS Keychain, cloud secret managers and others. A vault and providers can be used together: `vault://`, `bao://` and `kh://` go to OpenBao, `ext://` to the provider.
