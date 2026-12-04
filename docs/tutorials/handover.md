# Tutorial: handing over a secret in the chat

## Goal

At the end you will see a value typed in the chat as `/kh <value>` reach an API without reaching the model: the prompt hook keeps it in the session's own corner of the vault, the agent uses it by a `kh://` reference, and it expires, stays private to its session and never slips through.

Every command and output below comes from a real run, recorded in `demo/tutorials/handover/expected/` and checked by `kh-tutorials check`.

**Who plays the chat client.** `khcall '+typed=<line>'` is the user typing a line in the chat: it runs the prompt hook (`keyholder-mcp stash --hook`) with that line, exactly as Claude Code does, and prints what the user's screen would show. `kh://LAST` in a later argument stands for the reference that line was kept as, which is new on every run. The typed value is fake, like every value in the tutorials.

## Run it

```bash
cargo run -p kh-tutorials -- run handover
cargo run -p kh-tutorials -- check handover
```

Source: [`tools/tutorials/src/tutorials/handover.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/handover.rs). It needs Linux, macOS or WSL, as `/kh` does.

## 1. The user gives a value, the agent uses it by reference

The user types `/kh pw-fake-typed-in-the-chat`. The hook answers on the user's screen and the line stops there. `keyholder_list` then shows the value under `temporary`, by name and remaining time. The agent puts `{{kh://<id>}}` in a header; the test API receives the typed value and the agent reads `[hidden:kh://<id>]`. The audit lines on stderr carry the reference, never the value.

```text
--8<-- "demo/tutorials/handover/expected/01-give.txt"
```

## 2. The value expires

With `KEYHOLDER_TEMP_TTL=3s`, five seconds later the reference no longer resolves and `keyholder_list` no longer shows it. The error tells the agent what to ask the user for. The default is `1h`.

```text
--8<-- "demo/tutorials/handover/expected/02-expiry.txt"
```

## 3. The value belongs to its session

The value is in the cubbyhole of the session's own token. A second session, opened with another token of the same policy, does not list it and cannot use its reference: OpenBao gives each token a cubbyhole no other token can read.

```text
--8<-- "demo/tutorials/handover/expected/03-private.txt"
```

## 4. Other lines pass, and a `/kh` line never does

An ordinary prompt goes to the model as typed. `/kh` with no value is held back with a hint. And when no session can take the value (here the hook runs for a project with no agent running), the line is still blocked: the hook's answer is a `block` decision, and the value is not in it.

```text
--8<-- "demo/tutorials/handover/expected/04-other-lines.txt"
```

## What this does not show

The tutorial runs the hook the way Claude Code does, but it is not Claude Code. The limits that come from the chat client are in the [security model](../security.md#a-secret-typed-in-the-chat-kh): the client itself and other prompt hooks installed on the machine receive the typed line, and `keyholder-mcp stash` in a terminal is the way around them.
