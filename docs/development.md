# Development

## Requirements

| Tool | Version | Use |
| --- | --- | --- |
| Rust, through [rustup](https://rustup.rs) | 1.100.1, pinned in `rust-toolchain.toml` | Build and test. rustup installs the pinned toolchain on the first `cargo` call |
| A C compiler | any | The TLS library (`aws-lc`) is compiled from source |
| OpenBao (`bao`) | 2.7.x tested | Tutorials and manual tests |
| `curl` | any | The command the agent runs in the tutorials (`python3` too, for the masking tutorial only) |
| Docker | any | The logins tutorial, which runs in a container with accounts and an SSH server of its own |

## First build

The whole project is Rust, edition 2024. `Cargo.lock` is committed; `--locked` makes the build use it as committed, checksums included:

```bash
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

The binaries:

```bash
cargo build --release --locked --bins     # target/release/keyholder-mcp and target/release/khcall (.exe on Windows)
```

## Layout

| Path | What |
| --- | --- |
| `src/main.rs` | The `keyholder-mcp` binary: the MCP server, `exec` and `stash` |
| `src/bin/khcall.rs` | The debugging MCP client |
| `src/*.rs` | The modules: `server`, `runner`, `bao`, `refs`, `mask`, `exec`, `stash`, `inbox`, `config`, `clock`, `error` ([Architecture](architecture.md#modules)) |
| `tests/fixtures/kh_helper.rs` | The `kh-helper` example, the child process of the runner and `exec` tests |
| `tools/attribution-guard/` | The maintainer's attribution guard: the git and editor hooks and the GitHub workflow |
| `tools/tutorials/` | `kh-tutorials`: the executable tutorials and what runs them |
| `tools/site/` | `kh-site`: builds the documentation site |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The crate, its locked dependencies and the pinned toolchain |
| `deploy/` | Example OpenBao policies, the server configuration and the themed vault UI |
| `demo/tutorials/` | The tutorials' transcripts: `out/` (the last run) and `expected/` (recorded) |
| `docs/` | This site (English), `docs/pt-BR/` (Portuguese) |
| `.aurumcode/` | Code review rules ([Code review](review.md)) |
| `.github/workflows/` | CI, code review, documentation site |

## Tests

```bash
cargo test --workspace --locked
```

The runner and `exec` tests start the `kh-helper` example (`tests/fixtures/kh_helper.rs`) as their child process, a program of the project's own that `cargo test` builds, so they run the same on Windows, Linux and macOS, without a shell. `KH_TEST_HELPER` picks what it does. The vault tests talk to a fake OpenBao inside the test process (`src/bao/tests.rs`), with no external network.

Every crate of the workspace denies `unwrap`, `expect` and `panic!` outside tests (`[workspace.lints]` in `Cargo.toml`), and Clippy fails on them: no panic on a request path.

## Tutorials

```bash
cargo run -p kh-tutorials -- test all          # or one name, for example: test quickstart
```

They need `bao` and `curl` on `PATH`; `KH_BIN_DIR=<dir>` uses prebuilt `keyholder-mcp` and `khcall` instead of building them. The masking and cloud tutorials need more; see [Tutorials](tutorials/index.md#running-them).

When a change alters an output on purpose, run the tutorial, review `out/`, record it with `cargo run -p kh-tutorials -- accept <name>` and commit both. CI fails when `out/` and `expected/` disagree.

## Documentation site

The site is built by `kh-site` (`tools/site/`), a small generator of the project's own: Markdown from `docs/`, the navigation from `tools/site/src/nav.rs`, the look from `tools/site/src/style.rs`. No Python, no container.

```bash
cargo run -p kh-site -- build     # writes ./site
```

Open `site/index.html` in a browser. The same build draws what the project is shown with elsewhere, from the recorded quickstart run: an animated terminal (`assets/demo.svg`, used in the README), the card for link previews (`assets/card.svg` and `card.png`) and a deck of eight slides in each language (`deck/`), which prints one slide per sheet. The build fails when a page of the navigation is missing in either language, when a link between pages points at a page or a heading that does not exist, or when an included transcript is missing. Tutorial pages include the files in `demo/tutorials/*/expected/` at build time, so the outputs on the site are always the checked ones. Every English page has a Portuguese counterpart under `docs/pt-BR/`; change both in the same pull request.

## CI

| Workflow | Runs |
| --- | --- |
| `ci.yml` | The pipeline. Jobs `test (ubuntu-latest)`, `test (windows-latest)` and `test (macos-latest)`: `cargo fmt --check` (Linux), `cargo clippy` with warnings as errors, `cargo test`, `cargo build`. Job `tutorials`: every tutorial and its `--check`, on Linux. Then, on a pull request, the AurumCode gate (`aurumcode/policy-gate`: project rules, gitleaks, Semgrep), which never approves |
| `release.yml` | When `main` gets a CHANGELOG version with no release yet (or on a `v*` tag): a version job, then one build job per platform on a runner of that system (Linux on Ubuntu 22.04), then the publish job, with `SHA256SUMS` and the CHANGELOG section. Six platforms: Linux, macOS and Windows, amd64 and arm64. It fails if the version in `Cargo.toml` differs from the release version |
| `docs.yml` | Builds the site with `--strict` on every PR; publishes it to GitHub Pages from `main` |
| `attribution.yml` | The maintainer's own: strips AI attribution from the maintainer's pull requests, issues and comments, with `tools/attribution-guard/`. Contributors are not affected |

## AurumCode gate in your agent

`.mcp.json` registers [`aurumcode mcp`](https://github.com/Mpaape/AurumCode/blob/v2.1.0/docs/agentes.md) for Claude Code, so the agent can ask the same gate the CI uses (`aurum_gate`, `aurum_review`, `aurum_rules`, `aurum_explain`) before it commits. It needs the `aurumcode` binary on the `PATH` and your key in the shell that starts Claude Code; the key is never written to the file:

```bash
read -s LLM_API_KEY && export LLM_API_KEY     # provider defaults: Anthropic, claude-haiku-5-5
claude                                         # approve the project server "aurum" once
```

Without a working provider the gate answers `inconclusive`, never `pass`.

## Branches and releases

Two branches only: `dev`, where every change lands, and `main`, what is released. `main` changes only through a pull request from `dev`, merged with a merge commit after its checks pass; then `dev` is fast-forwarded to `main`. Contributors open pull requests into `dev` from a fork. Details and the exact steps: [CONTRIBUTING.md](https://github.com/Mpaape/keyholder-mcp/blob/main/CONTRIBUTING.md#branches).

To release, move the `## Unreleased` entries under `## X.Y.Z - date` in `CHANGELOG.md` on `dev`, set the same version in `Cargo.toml` (and run `cargo update -w` so `Cargo.lock` follows), and ship it to `main`. `release.yml` sees a version without a release, creates the tag `vX.Y.Z` on that commit and publishes the binaries.

## Contributing

See [CONTRIBUTING.md](https://github.com/Mpaape/keyholder-mcp/blob/main/CONTRIBUTING.md): branch from `dev`, test, update both languages of the docs and the CHANGELOG, open the pull request into `dev`.

English is the primary language of the repository: code, comments, messages and commits. Portuguese is the second language of the documentation.
