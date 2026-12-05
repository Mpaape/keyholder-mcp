# Começando

Esta página leva você do zero a um agente chamando uma API com uma credencial que ele nunca vê. Cada passo aponta para a referência ou o tutorial que o explica a fundo.

## O caminho curto

```bash
keyholder-mcp setup                    # uma vez: um cofre seu nesta máquina, registrado no Claude Code e no Codex
keyholder-mcp set OPENAI_API_KEY       # pede o valor sem mostrar
```

Reinicie o Claude Code e peça ao agente. O `setup` instala o OpenBao sozinho no Linux, no macOS e no Windows, o cofre se destranca sozinho depois de reiniciar, e o `keyholder-mcp update` mantém o Keyholder e o OpenBao em dia. O [tutorial do cofre pessoal](tutorials/personal.md) mostra cada passo. O resto desta página monta um cofre à mão: para uma equipe, um servidor ou um cofre que você já administra.

## 1. Requisitos

| Ferramenta | Versão | Para quê |
| --- | --- | --- |
| [Rust](https://rustup.rs), pelo rustup, e um compilador C | toolchain fixada no `rust-toolchain.toml` | Compilar o `keyholder-mcp` (dispensável com o binário de uma release) |
| [OpenBao](https://openbao.org/docs/install/) (`bao`) | 2.7.x testado | O cofre |
| Um cliente MCP | Claude Code, Cursor, Codex... | O agente |

## 2. Instalar

**Binário de uma release.** Baixe o arquivo do seu sistema em [Releases](https://github.com/Mpaape/keyholder-mcp/releases) (Linux, macOS e Windows, amd64 e arm64). Cada um traz o `keyholder-mcp` e o `khcall`. Os binários de Linux precisam de glibc 2.35 ou superior (Ubuntu 22.04+, Debian 12+). Confira antes de extrair:

```bash
sha256sum --check --ignore-missing SHA256SUMS     # macOS: shasum -a 256 --check --ignore-missing SHA256SUMS
```

**Pelo código-fonte:**

```bash
git clone https://github.com/Mpaape/keyholder-mcp.git
cd keyholder-mcp
cargo test --workspace --locked
cargo build --release --locked --bins
./target/release/keyholder-mcp -version
```

O rustup instala a toolchain fixada na primeira chamada do `cargo`. A compilação também precisa de um compilador C, porque a biblioteca de TLS (`aws-lc`) é compilada a partir do código-fonte. O resultado é `target/release/keyholder-mcp` e `target/release/khcall`, o cliente opcional para depurar (`.exe` no Windows).

Coloque os dois binários num diretório do seu `PATH`.

## 3. Subir um cofre

Para experimentar, o servidor **dev** do OpenBao basta. Ele guarda tudo em memória, escuta em `127.0.0.1:8200` sem TLS e perde tudo ao parar: nunca use com segredos reais.

```bash
bao server -dev -dev-root-token-id=root-dev
```

Para uso real, rode um OpenBao persistente com TLS: [Cofre persistente](server.md) monta um passo a passo, e [Windows e WSL](windows-wsl.md) diz onde rodá-lo.

## 4. Guardar um segredo e uma política

**Pelo navegador:** `keyholder-mcp console` faz os passos 4 e 5 numa página: entre (com `root-dev` nesta primeira vez), guarde o segredo e emita a sessão, com a configuração do seu cliente já preenchida. Veja [Console](console.md) e siga para o passo 7. Os passos abaixo fazem o mesmo com a linha de comando `bao`.


Em outro terminal, como administrador do cofre:

```bash
export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=sua-chave-de-api
bao policy write my-project-read deploy/policy-project-read.hcl
```

A [política](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-project-read.hcl) só permite ler e listar `secret/my-project/*`.

## 5. Emitir um token embrulhado

```bash
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

O valor impresso é um token **embrulhado**: pode ser desembrulhado uma vez, em até 5 minutos, e o token de dentro dura no máximo 8 horas. Entregue-o ao `keyholder-mcp` por `BAO_WRAPPING_TOKEN`. Por que isso é mais seguro: [Acesso temporário](tutorials/access.md).

## 6. Ligar o agente

Adicione o `keyholder-mcp` ao seu cliente MCP com estas variáveis. Passos exatos para Claude Code, Cursor e Codex: [Clientes MCP](clients.md).

| Variável | Exemplo |
| --- | --- |
| `BAO_ADDR` | `http://127.0.0.1:8200` |
| `BAO_WRAPPING_TOKEN` | o valor do passo 5 |
| `KEYHOLDER_SCOPE` | `my-project` |
| `KEYHOLDER_ALLOW` | `curl,aws,gcloud` |

## 7. Pedir ao agente

> Liste as credenciais que você tem e chame https://api.example.com/health com o token da API.

O agente chama `keyholder_list`, vê `vault://my-project/dev/API_TOKEN` e chama `keyholder_run` com `{{vault://my-project/dev/API_TOKEN}}` num cabeçalho. A resposta que ele lê vem com o valor mascarado.

## 8. Entregar ao agente um segredo que não está no cofre

Não cole o valor na conversa. No Claude Code, com o [hook de prompt](clients.md#kh-entregar-um-segredo-pelo-chat) instalado, digite `/kh pw-fake-typed-in-the-chat`: o Keyholder guarda o valor no cofre, bloqueia a linha antes de o modelo recebê-la e mostra a você uma referência `{{kh://<id>}}` para passar ao agente. Com qualquer outro cliente, ou para deixar o valor totalmente fora do cliente de chat, rode `keyholder-mcp stash` num terminal. Como funciona e os limites: [Configuração](configuration.md#kh-um-segredo-entregue-no-chat).

## Conferir sem agente

O `khcall` é um cliente MCP mínimo para depuração. Ele sobe o servidor, chama tools numa sessão e imprime JSON:

```bash
export BAO_ADDR=http://127.0.0.1:8200 KEYHOLDER_SCOPE=my-project KEYHOLDER_ALLOW=curl
BAO_WRAPPING_TOKEN=<token embrulhado> khcall keyholder_status keyholder_list
```

O [tutorial de início rápido](tutorials/quickstart.md) mostra a saída real completa.

## Próximos passos

- [Tutoriais](tutorials/index.md): cada comportamento, com saídas reais.
- [Configuração](configuration.md): cada variável, tool e campo.
- [Modelo de segurança](security.md): o que é protegido e o que não é.
