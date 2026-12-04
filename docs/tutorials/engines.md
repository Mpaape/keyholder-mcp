# Tutorial: secrets made when they are used

## Goal

Some credentials should not be stored at all: a one-time code changes every thirty seconds, and a certificate is better issued for the task. At the end the agent will have used both by reference, each made by OpenBao at the moment of the run.

Every command and output below comes from a real run against OpenBao, recorded in `demo/tutorials/engines/expected/` and checked by `kh-tutorials check`.

## Run it

```bash
cargo run -p kh-tutorials -- run engines       # needs bao, curl, openssl and cargo
cargo run -p kh-tutorials -- check engines
```

Source: [`tools/tutorials/src/tutorials/engines.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/engines.rs). The agent may use the two paths because they are in `KEYHOLDER_DYNAMIC=totp/code/my-app,pki/issue/agent`.

## 1. A one-time code

OpenBao's TOTP engine keeps the seed of a second factor and gives the code of the moment. The agent writes `{{bao://totp/code/my-app#code}}`; it never sees the seed, and the code it used is masked. `keyholder_list` shows the path and how to use it.

```text
--8<-- "demo/tutorials/engines/expected/01-one-time-code.txt"
```

## 2. A certificate for a name

The PKI engine issues a certificate when asked, for the name in the request. Parameters go after the path, as in a URL: `?common_name=svc.example.test&ttl=10m`. With parameters Keyholder asks the engine to make the secret; `#certificate` and `#private_key` of the same path and parameters come from the same answer, and the lease is revoked when the command ends.

```text
--8<-- "demo/tutorials/engines/expected/02-certificate.txt"
```

## Other engines

Any path of an engine works the same way once it is in `KEYHOLDER_DYNAMIC`: a database user made for the run (`{{bao://database/creds/readonly#username}}` and `#password`, shown against a real PostgreSQL in [Database passwords](database.md)), a signed SSH key (`{{bao://ssh/sign/deploy?public_key=...#signed_key}}`), cloud credentials ([Cloud credentials](cloud.md)). The SSH line is the only one of these not run in this project's CI. The syntax is in [Configuration](../configuration.md#dynamic-credentials).
