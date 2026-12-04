# Arquitetura

O Keyholder se apoia no OpenBao em vez de ter um cofre próprio. O OpenBao guarda e criptografa os segredos, emite tokens de curta duração, mantém leases, aplica políticas, oferece login com TOTP e uma interface web. O Keyholder acrescenta a única peça que falta: um servidor MCP e um runner que usam a credencial **pelo** agente sem devolvê-la **ao** agente.

## Componentes

```mermaid
flowchart TB
    subgraph agentside ["Lado do agente"]
      client["Cliente MCP<br/>(Claude Code, Cursor, Codex)"]
      kh["keyholder-mcp<br/>token só em memória"]
      child["comando permitido<br/>(processo filho)"]
    end
    subgraph vaultside ["Lado do cofre"]
      bao["OpenBao<br/>KV v2, tokens, leases, auditoria"]
    end
    human["Você<br/>(interface web ou CLI bao, TOTP)"]
    client -- "stdio: tools, só nomes" --> kh
    kh -- "HTTP: desembrulhar, ler, listar" --> bao
    kh -- "exec, sem shell,<br/>ambiente limpo" --> child
    child --> ext["API / nuvem"]
    human -- "guardar segredos,<br/>emitir token embrulhado" --> bao
```

| Componente | Origem | Papel |
| --- | --- | --- |
| OpenBao | existente ([openbao.org](https://openbao.org)) | Segredos, tokens com TTL, leases, políticas, TOTP, interface web, auditoria |
| `keyholder-mcp` | este projeto | Tools MCP, late binding, mascaramento, lista de comandos, escopo; `exec` para um serviço no host; `stash` para um valor digitado pelo usuário |
| `khcall` | este projeto | Cliente de depuração e motor dos tutoriais |

## Fluxo de acesso

```mermaid
sequenceDiagram
    actor Voce as Você
    participant Bao as OpenBao
    participant KH as keyholder-mcp
    participant Agente
    Voce->>Bao: login (userpass/OIDC + TOTP)
    Voce->>Bao: token create -ttl -wrap-ttl
    Bao-->>Voce: token embrulhado (uso único)
    Voce->>KH: inicia com BAO_WRAPPING_TOKEN
    KH->>Bao: desembrulha
    Bao-->>KH: token de cliente (só em memória)
    Agente->>KH: keyholder_run {{vault://...}}
    KH->>Bao: lê o campo
    KH->>KH: executa o comando, mascara a saída
    KH-->>Agente: saída mascarada
    Note over KH,Bao: Fim do TTL: leituras dão 403,<br/>as tools pedem renovação fora do chat
```

## Um segredo entregue no chat

Quando o usuário digita `/kh <valor>` no Claude Code, o valor dá a volta no modelo, não passa por ele. Detalhes: [Configuração](configuration.md#kh-um-segredo-entregue-no-chat); limites: [Modelo de segurança](security.md#um-segredo-digitado-no-chat-kh).

```mermaid
sequenceDiagram
    actor Voce as Você
    participant Chat as Claude Code
    participant Hook as stash --hook
    participant KH as keyholder-mcp
    participant Bao as OpenBao
    participant Modelo
    Voce->>Chat: /kh valor
    Chat->>Hook: UserPromptSubmit, a linha digitada
    Hook->>KH: o valor, por um socket Unix
    KH->>Bao: grava no cubbyhole do token
    KH-->>Hook: kh://id
    Hook-->>Chat: bloqueia o prompt
    Chat-->>Voce: guardado como kh://id, não enviado ao modelo
    Note over Chat,Modelo: a linha bloqueada nunca chega ao modelo
    Voce->>Chat: use kh://id para entrar
    Chat->>Modelo: esse prompt, só com a referência
    Modelo->>KH: keyholder_run {{kh://id}}
    KH->>Bao: lê o cubbyhole
    KH->>KH: executa o comando, mascara a saída
    KH-->>Modelo: saída mascarada
```

O hook e o servidor são dois processos do mesmo binário. Eles se encontram por um socket Unix num diretório privado do usuário, com o nome derivado do diretório do projeto, que o Claude Code informa tanto aos hooks quanto aos servidores MCP.

## Módulos

Um crate Rust. O `src/main.rs` é o binário `keyholder-mcp` (o servidor, o `exec` e o `stash`) e o `src/bin/khcall.rs` é o cliente de depuração.

| Caminho | Responsabilidade | Depende de |
| --- | --- | --- |
| `src/main.rs` | Escolhe o servidor, o `exec`, o `stash`, o `console` ou o auxiliar askpass; lê a configuração; remove as variáveis de token do próprio ambiente | tudo abaixo |
| `src/server.rs` | Abre a sessão, serve as três tools MCP, escreve a linha de auditoria, liga o runner ao cofre | `runner`, `bao`, `inbox`, `config`, `rmcp` |
| `src/runner.rs` | Lista de comandos, expansão de placeholders, o que o filho recebe (argumentos, ambiente, arquivos, entrada padrão), exec sem shell, filtro de ambiente, limites | `refs`, `mask`, `askpass` |
| `src/runner/agent.rs` | Um ssh-agent para uma execução, para `ssh_keys` | `ssh-agent`, `ssh-add` |
| `src/console.rs` | `keyholder-mcp console`: a página local para entrar, guardar valores, emitir sessões e entregar um valor; suas proteções (loopback, chave de abertura e cookie, host, origem, token do formulário) | `bao`, `inbox`, `axum` |
| `src/bao/admin.rs` | O que só o console faz com o token da pessoa: gravar e remover valores, gravar a política de leitura, emitir um token de sessão embrulhado, sair | `bao` |
| `src/askpass.rs` | As respostas de `askpass` e o auxiliar que ssh, sudo e git executam para obtê-las | `serde_json` |
| `src/provider.rs` | Cofres fora do OpenBao: roda o comando do operador para uma referência `ext://` | biblioteca padrão |
| `src/bao.rs` | Cliente do OpenBao: unwrap ou login, leitura do KV v2, listagem, status, leituras e escritas dinâmicas com revogação de lease, os valores temporários da sessão, erros limpos | `refs`, `reqwest` |
| `src/refs.rs` | Leitura de `vault://caminho/CHAVE`, `bao://caminho?params#campo`, `kh://id`, `ext://provedor/entrada` e `{{...}}`, checagem de escopo | `regex` |
| `src/mask.rs` | Troca valores conhecidos, e suas codificações comuns, por `[hidden:<ref>]` | `base64` |
| `src/exec.rs` | `keyholder-mcp exec`: um serviço com os segredos no ambiente | `bao`, `refs`, `runner` (filtro de ambiente) |
| `src/stash.rs` | `keyholder-mcp stash`: reconhece uma linha `/kh`, responde ao hook de prompt com um bloqueio, lê um valor digitado num terminal | `inbox` |
| `src/inbox.rs` | O socket Unix entre o `stash` e o servidor: diretório privado, checagem de mesmo usuário, entra um valor, sai uma referência | `bao` |
| `src/config.rs` | As variáveis `KEYHOLDER_*` | `refs`, `runner` |
| `src/clock.rs` | Datas, durações e a linha de log no stderr | biblioteca padrão |
| `src/error.rs` | Um tipo de erro com categoria; a mensagem nunca leva um valor | biblioteca padrão |
| `src/bin/khcall.rs` | Cliente MCP mínimo | `rmcp` |

`runner`, `refs` e `mask` nunca usam `bao`, `reqwest` nem o SDK do MCP. O runner só conhece uma sessão pelo trait `runner::Session`; `server`, `exec` e `main` fazem a ligação, e só o `server` entrega ao runner a sessão do cofre. Um novo backend (outro cofre, credenciais dinâmicas de nuvem) é uma nova `Session`, não uma mudança no runner. A revisão de código cobra essa direção (`solid#solid-d`, veja [Revisão de código](review.md)).

O crate proíbe `unwrap`, `expect` e `panic!` fora dos testes, então nenhum caminho de requisição pode dar panic.

Outros códigos no repositório: `tests/fixtures/kh_helper.rs`, o exemplo `kh-helper` que os testes do runner e do `exec` iniciam como processo filho, e `tools/attribution-guard/`, o guard de atribuição do mantenedor.

## Stack

| Camada | Escolha | Por quê |
| --- | --- | --- |
| Linguagem | Rust, edição 2024; toolchain fixada no `rust-toolchain.toml` | Um binário por sistema, sem runtime, sem coletor de lixo; segurança de memória sem ele |
| MCP | [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) 3.12 | O SDK oficial em Rust, transporte stdio |
| Cliente do cofre | A API HTTP do OpenBao, chamada direto com `reqwest` 0.13 sobre `rustls` | Não existe cliente oficial do OpenBao para Rust. As chamadas são poucas: `sys/wrapping/unwrap`, `sys/health`, `sys/seal-status`, `data` e `metadata` do KV v2, `auth/token/lookup-self`, as leituras dos caminhos dinâmicos, `sys/leases/revoke` e `cubbyhole/keyholder/*` |
| Runtime assíncrono | `tokio` | Processos filhos, tempos limite, sinais, o socket Unix |
| Execução | `tokio::process::Command` | Lista de argumentos, sem shell |
| Cofre | OpenBao, KV v2 | Código aberto (MPL-2.0), Linux Foundation |
