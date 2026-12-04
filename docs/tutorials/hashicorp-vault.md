# Tutorial: HashiCorp Vault as the vault

## Goal

OpenBao began as a fork of HashiCorp Vault, and the two speak the same HTTP API. At the end you will have seen Keyholder do the same three things against a real Vault: use a stored secret, keep a value handed over in the chat, and get a certificate made for one run.

Every command and output below comes from a real run against HashiCorp Vault 2.2.2, in its official container image, recorded in `demo/tutorials/hashicorp-vault/expected/` and checked by `kh-tutorials check`.

## Run it

```bash
cargo run -p kh-tutorials -- run hashicorp-vault      # needs Docker, bao, curl, openssl and cargo
cargo run -p kh-tutorials -- check hashicorp-vault
```

Source: [`tools/tutorials/src/tutorials/hashicorp_vault.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/hashicorp_vault.rs). The human's side uses the `bao` command line here too: it talks to a Vault server the same way. Keyholder reads `VAULT_ADDR`, `VAULT_TOKEN` and the other `VAULT_` variables when the `BAO_` ones are not set.

## 1. A stored secret

`server_version` in the status is Vault's own.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/01-secret.txt"
```

## 2. A value handed over in the chat

`/kh` keeps the value in the session token's cubbyhole, which Vault has too.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/02-handover.txt"
```

## 3. A certificate for one run

Vault's PKI engine issues the certificate for the name in the reference, and the lease is revoked when the command ends.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/03-certificate.txt"
```

## What differs

Nothing in Keyholder's configuration. The engines and login methods each server ships with differ: Vault has LDAP and the cloud engines built in, OpenBao gets them as plugins. Vault is under the Business Source License; this project only runs its official image in a test.
