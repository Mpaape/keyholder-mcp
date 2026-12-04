# Windows and WSL

`keyholder-mcp` is a single binary for Windows, Linux and macOS, and CI runs the tests on all three. The question on Windows is where OpenBao runs and how the agent's side reaches it.

## Recommended topology

Run **OpenBao inside WSL** (or in a container), and let Windows reach it through `localhost`.

| Topology | How the other side connects | Risk |
| --- | --- | --- |
| **A. OpenBao in WSL or a container** (recommended) | Windows uses `localhost`, which [Microsoft documents](https://learn.microsoft.com/en-us/windows/wsl/networking) for apps running in WSL in the default NAT mode | The vault stops when WSL shuts down |
| B. OpenBao on Windows, WSL in NAT mode | WSL uses the Windows host IP | OpenBao must listen beyond `127.0.0.1`, which exposes it to the LAN |
| C. OpenBao on Windows, WSL in mirrored mode | `localhost` in both directions, per Microsoft | WSL → Windows over `127.0.0.1` has a reported, reproduced TCP handshake failure in mirrored mode ([microsoft/WSL#40343](https://github.com/microsoft/WSL/issues/40343)), even with `hostAddressLoopback=true` |

Whatever the topology, `keyholder-mcp` runs next to the MCP client (Windows or WSL, wherever the agent runs) and only needs `BAO_ADDR` and the wrapped token.

## Install OpenBao

Per the [OpenBao install page](https://openbao.org/docs/install/): Homebrew on macOS, packages for the main Linux distributions, container images (`ghcr.io/openbao/openbao`), and a zip with the `bao` binary (`bao.exe` on Windows). The same page recommends disabling or encrypting swap, so secrets are not paged to disk; on Windows:

```powershell
fsutil behavior query encryptpagingfile
```

## Dev server versus real use

`bao server -dev` is for trying things out: data in memory, `127.0.0.1:8200`, no TLS, lost on restart ([OpenBao docs](https://openbao.org/docs/concepts/dev-server/)). Real use needs persistent storage, TLS and an unseal policy; the server starts **sealed** after every restart ([seal concepts](https://openbao.org/docs/concepts/seal/)). [Persistent vault](server.md) sets it up.

## `/kh` needs WSL

Handing over a secret from the chat ([`/kh`](configuration.md#kh-a-secret-handed-over-in-the-chat)) uses a Unix socket between the prompt hook and the server, so it works on Linux, macOS and WSL only. On native Windows the hook still blocks a `/kh` line, so it never reaches the model, and says that the value could not be kept. To use `/kh` on a Windows machine, run Claude Code and `keyholder-mcp` inside WSL.

## Building on Windows

With Rust installed through [rustup](https://rustup.rs) and a C compiler:

```powershell
cargo test --workspace --locked
cargo build --release --locked --bins     # target\release\keyholder-mcp.exe and khcall.exe
```

The runner tests start the `kh-helper` example, a program of the project's own, as the child process, so they run on Windows without a shell.
