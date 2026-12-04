# Tutorial: masking and its limit

## Goal

At the end you will see masking work on a value the API reflects back and on the same value in base64, and see exactly where it stops working.

Every command and output below comes from a real run, recorded in `demo/tutorials/masking/expected/` and checked by `kh-tutorials check`.

## Run it

```bash
cargo run -p kh-tutorials -- run masking
cargo run -p kh-tutorials -- check masking
```

Source: [`tools/tutorials/src/tutorials/masking.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/masking.rs).

## 1. A reflected value is masked

The API puts the received header in its answer. The agent reads the reference, not the value.

```text
--8<-- "demo/tutorials/masking/expected/01-reflected.txt"
```

## 2. The value in base64 is masked too

Programs often print a credential encoded: `curl -v -u user:password` shows the pair in base64. Keyholder hides the value as it is and in base64 (alone or inside a longer text), hexadecimal, URL encoding and as a JSON string, and each line of a value of several lines, such as a private key. Here an interpreter encodes the token and the agent still reads the label. (`python3` is allowed in this tutorial **only** for this and the next case.)

```text
--8<-- "demo/tutorials/masking/expected/02-encoded.txt"
```

## 3. LIMIT: a transformation no mask knows

The interpreter prints the value backwards and the agent reads it. A mask can only look for forms it knows; this is why the allow list must never include interpreters or shells (`sh`, `bash`, `python3`, `node`, `env`).

```text
--8<-- "demo/tutorials/masking/expected/03-limit.txt"
```
