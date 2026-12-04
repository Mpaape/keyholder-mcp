# Desenvolvimento

## Requisitos

| Ferramenta | Versão | Uso |
| --- | --- | --- |
| Rust, pelo [rustup](https://rustup.rs) | 1.100.1, fixada no `rust-toolchain.toml` | Compilar e testar. O rustup instala a toolchain fixada na primeira chamada do `cargo` |
| Um compilador C | qualquer | A biblioteca de TLS (`aws-lc`) é compilada a partir do código-fonte |
| OpenBao (`bao`) | 2.7.x testado | Tutoriais e testes manuais |
| `curl` | qualquer | O comando que o agente roda nos tutoriais (`python3` também, só no tutorial de mascaramento) |
| Docker | qualquer | O tutorial de logins, que roda num contêiner com contas e servidor SSH próprios |

## Primeira compilação

O projeto inteiro é Rust, edição 2024. O `Cargo.lock` está no repositório; `--locked` faz a compilação usá-lo como está, com os checksums:

```bash
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

Os binários:

```bash
cargo build --release --locked --bins     # target/release/keyholder-mcp e target/release/khcall (.exe no Windows)
```

## Estrutura

| Caminho | O quê |
| --- | --- |
| `src/main.rs` | O binário `keyholder-mcp`: o servidor MCP, o `exec` e o `stash` |
| `src/bin/khcall.rs` | O cliente MCP de depuração |
| `src/*.rs` | Os módulos: `server`, `runner`, `bao`, `refs`, `mask`, `exec`, `stash`, `inbox`, `config`, `clock`, `error` ([Arquitetura](architecture.md#modulos)) |
| `tests/fixtures/kh_helper.rs` | O exemplo `kh-helper`, o processo filho dos testes do runner e do `exec` |
| `tools/attribution-guard/` | O guard de atribuição do mantenedor: os hooks do git e do editor e o workflow do GitHub |
| `tools/tutorials/` | `kh-tutorials`: os tutoriais executáveis e o que os roda |
| `tools/site/` | `kh-site`: gera o site de documentação |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | O crate, as dependências travadas e a toolchain fixada |
| `deploy/` | Políticas de exemplo do OpenBao, a configuração do servidor e a interface do cofre com tema |
| `demo/tutorials/` | As transcrições dos tutoriais: `out/` (a última execução) e `expected/` (gravada) |
| `docs/` | Este site (inglês), `docs/pt-BR/` (português) |
| `.aurumcode/` | Regras de revisão de código ([Revisão de código](review.md)) |
| `.github/workflows/` | CI, revisão de código, site de documentação |

## Testes

```bash
cargo test --workspace --locked
```

Os testes do runner e do `exec` iniciam o exemplo `kh-helper` (`tests/fixtures/kh_helper.rs`) como processo filho, um programa do próprio projeto que o `cargo test` compila, então rodam igual no Windows, Linux e macOS, sem shell. `KH_TEST_HELPER` escolhe o que ele faz. Os testes do cofre conversam com um OpenBao falso dentro do processo de teste (`src/bao/tests.rs`), sem rede externa.

Todo crate do workspace proíbe `unwrap`, `expect` e `panic!` fora dos testes (`[workspace.lints]` no `Cargo.toml`), e o Clippy reprova quando aparecem: sem panic no caminho de uma requisição.

## Tutoriais

```bash
cargo run -p kh-tutorials -- test all          # ou um nome, por exemplo: test quickstart
```

Eles precisam de `bao` e `curl` no `PATH`; `KH_BIN_DIR=<dir>` usa `keyholder-mcp` e `khcall` já compilados em vez de compilar. Os tutoriais de mascaramento e de nuvem precisam de mais; veja [Tutoriais](tutorials/index.md#como-rodar).

Quando uma mudança altera uma saída de propósito, rode o tutorial, revise `out/`, grave com `cargo run -p kh-tutorials -- accept <nome>` e faça commit dos dois. O CI falha quando `out/` e `expected/` divergem.

## Site de documentação

O site é gerado pelo `kh-site` (`tools/site/`), um gerador pequeno do próprio projeto: Markdown de `docs/`, a navegação em `tools/site/src/nav.rs`, a aparência em `tools/site/src/style.rs`. Sem Python, sem contêiner.

```bash
cargo run -p kh-site -- build     # grava ./site
```

Abra `site/index.html` num navegador. A mesma geração desenha o material com que o projeto é mostrado em outros lugares, a partir da execução gravada do início rápido: um terminal animado (`assets/demo.svg`, usado no README), o cartão para prévias de link (`assets/card.svg` e `card.png`) e uma apresentação de oito slides em cada idioma (`deck/`), que imprime um slide por folha. A geração falha quando uma página da navegação falta em um dos idiomas, quando um link entre páginas aponta para uma página ou um título que não existe, ou quando falta uma transcrição incluída. As páginas de tutorial incluem os arquivos de `demo/tutorials/*/expected/` na geração, então as saídas no site são sempre as conferidas. Cada página em inglês tem uma equivalente em `docs/pt-BR/`; altere as duas no mesmo pull request.

## CI

| Workflow | Roda |
| --- | --- |
| `ci.yml` | O pipeline. Jobs `test (ubuntu-latest)`, `test (windows-latest)` e `test (macos-latest)`: `cargo fmt --check` (Linux), `cargo clippy` com avisos como erros, `cargo test`, `cargo build`. Job `tutorials`: cada tutorial e seu `--check`, no Linux. Depois, num pull request, o gate do AurumCode (`aurumcode/policy-gate`: regras do projeto, gitleaks, Semgrep), que nunca aprova |
| `release.yml` | Quando o `main` recebe uma versão do CHANGELOG ainda sem release (ou numa tag `v*`): um job de versão, depois um job de compilação por plataforma num runner daquele sistema (Linux no Ubuntu 22.04), depois o job de publicação, com `SHA256SUMS` e a seção do CHANGELOG. Seis plataformas: Linux, macOS e Windows, amd64 e arm64. Falha se a versão no `Cargo.toml` for diferente da versão da release |
| `docs.yml` | Gera o site com `--strict` em todo PR; publica no GitHub Pages a partir do `main` |
| `attribution.yml` | Uso do mantenedor: remove atribuição de IA dos pull requests, issues e comentários dele, com o `tools/attribution-guard/`. Não afeta contribuidores |

## Gate do AurumCode no seu agente

O `.mcp.json` registra o [`aurumcode mcp`](https://github.com/Mpaape/AurumCode/blob/v2.1.0/docs/agentes.md) para o Claude Code, então o agente consulta o mesmo gate do CI (`aurum_gate`, `aurum_review`, `aurum_rules`, `aurum_explain`) antes de commitar. Precisa do binário `aurumcode` no `PATH` e da sua chave no shell que abre o Claude Code; a chave nunca vai para o arquivo:

```bash
read -s LLM_API_KEY && export LLM_API_KEY     # padrões do provedor: Anthropic, claude-haiku-5-5
claude                                         # aprove o servidor de projeto "aurum" uma vez
```

Sem provedor funcionando o gate responde `inconclusive`, nunca `pass`.

## Branches e releases

Só dois branches: `dev`, onde toda mudança entra, e `main`, o que está publicado. O `main` só muda por pull request de `dev`, com merge commit depois que os checks passam; em seguida o `dev` avança até o `main`. Contribuidores abrem pull request para o `dev` a partir de um fork. Detalhes e passos: [CONTRIBUTING.md](https://github.com/Mpaape/keyholder-mcp/blob/main/CONTRIBUTING.md#português).

Para publicar uma versão, mova as entradas de `## Unreleased` para `## X.Y.Z - data` no `CHANGELOG.md` no `dev`, ponha a mesma versão no `Cargo.toml` (e rode `cargo update -w` para o `Cargo.lock` acompanhar) e leve ao `main`. O `release.yml` vê uma versão sem release, cria a tag `vX.Y.Z` nesse commit e publica os binários.

## Contribuir

Veja o [CONTRIBUTING.md](https://github.com/Mpaape/keyholder-mcp/blob/main/CONTRIBUTING.md#português): crie o branch a partir do `dev`, teste, atualize as duas línguas da documentação e o CHANGELOG, abra o pull request para o `dev`.

O inglês é a língua principal do repositório: código, comentários, mensagens e commits. O português é a segunda língua da documentação.
