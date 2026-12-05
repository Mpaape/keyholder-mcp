# Keyholder MCP

[![CI](https://github.com/Mpaape/keyholder-mcp/actions/workflows/ci.yml/badge.svg)](https://github.com/Mpaape/keyholder-mcp/actions/workflows/ci.yml)
[![Docs](https://github.com/Mpaape/keyholder-mcp/actions/workflows/docs.yml/badge.svg)](https://mpaape.github.io/keyholder-mcp/pt-BR/)
[![Licença: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Deixe agentes de IA usarem suas credenciais sem nunca vê-las.**

[English](README.md) · [Documentação](https://mpaape.github.io/keyholder-mcp/pt-BR/) · [Tutoriais](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/) · [Apresentação](https://mpaape.github.io/keyholder-mcp/pt-BR/deck/)

O Keyholder MCP é um servidor [MCP](https://modelcontextprotocol.io) sobre o [OpenBao](https://openbao.org). O agente vê os **nomes** das credenciais e pede para rodar comandos com elas; o valor só entra quando o comando executa (late binding), e a saída volta com o valor mascarado. O acesso é temporário: um token embrulhado, de uso único, com TTL.

![Um pedido: a API recebe o token, o agente lê um rótulo no lugar dele](https://mpaape.github.io/keyholder-mcp/assets/demo.svg)

```text
o agente pede: curl -H "Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}" https://api.example.com/health
o agente lê:   api says: hello, caller with header Authorization: Bearer [hidden:vault://my-project/dev/API_TOKEN]
```

> Situação: v0.9.0, todo em Rust, com um cofre pessoal num comando e um console no navegador. Testado de ponta a ponta contra o OpenBao 2.7.3, o HashiCorp Vault 2.2.2, o PostgreSQL e os programas reais (curl, ssh, sudo, su, git, pass, psql, a AWS CLI); cada tutorial é uma execução real e reconferida.

## Tools

| Tool | Faz | Devolve |
| --- | --- | --- |
| `keyholder_status` | Estado do cofre e da sessão | Selado ou não, TTL restante, políticas; nunca o token |
| `keyholder_list` | Referências no escopo do projeto e os valores que o usuário entregou com `/kh` | Só nomes `vault://` e `kh://` |
| `keyholder_run` | Roda um comando permitido com `{{vault://...}}` ou `{{kh://...}}` em `args`, `env`, `files`, `stdin`, `askpass`, `prompts` ou `ssh_keys`, e `credentials` de nuvem criadas para a execução | Código de saída, stdout e stderr mascarados, referências usadas |

## Início rápido

Baixe o `keyholder-mcp` para Linux, macOS ou Windows em [Releases](https://github.com/Mpaape/keyholder-mcp/releases), coloque-o no `PATH` e rode:

```bash
keyholder-mcp setup                    # uma vez: um cofre seu nesta máquina, registrado no Claude Code e no Codex
keyholder-mcp set OPENAI_API_KEY       # pede o valor sem mostrar; repita para cada chave
```

Reinicie o Claude Code e peça ao agente o que precisa. Ele vê `{{vault://me/keys/OPENAI_API_KEY}}`, nunca a chave. O `setup` instala o [OpenBao](https://openbao.org) sozinho (a versão que o Keyholder fixa, para Linux, macOS ou Windows, conferida com checksums escritos no Keyholder), guarda os dados do cofre na sua pasta de dados (`~/.local/share/keyholder` no Linux, `~/Library/Application Support/keyholder` no macOS, `%LOCALAPPDATA%\keyholder` no Windows) e o deixa rodando em segundo plano; depois de reiniciar, a próxima chamada do agente o inicia e destranca, então não há mais nada a configurar. Quando falta uma chave, o agente pede para você rodar `keyholder-mcp set NOME`. `keyholder-mcp ls` lista as chaves, `rm` remove uma, e `keyholder-mcp console` faz as duas coisas no navegador. O agente pode rodar `curl wget http gh git ssh scp rsync aws gcloud az kubectl helm docker psql mysql redis-cli`; `keyholder-mcp allow` mostra essa lista, `allow NOME` acrescenta um e `allow --remove NOME` tira um. `keyholder-mcp update` instala o Keyholder mais recente e leva o OpenBao à versão que ele fixa; o cofre nunca volta a uma versão anterior. No Windows, passe o valor ao `set` por um pipe: lá o prompt mostra o que você digita. Veja o [tutorial do cofre pessoal](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/personal/).

### Com um cofre que você já administra

Baixe o `keyholder-mcp` (e o cliente de depuração `khcall`) para Linux, macOS ou Windows em [Releases](https://github.com/Mpaape/keyholder-mcp/releases) e confira com o `SHA256SUMS`, ou compile com [Rust](https://rustup.rs) e um compilador C. Os binários de Linux precisam de glibc 2.35 ou superior (Ubuntu 22.04+, Debian 12+). Também é preciso o [OpenBao](https://openbao.org/docs/install/).

```bash
cargo build --release --locked --bins              # em target/release/; ou use o binário de uma release

bao server -dev -dev-root-token-id=root-dev        # em memória, nunca com segredos reais: veja Cofre persistente

export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=seu-token-de-api
bao policy write my-project-read deploy/policy-project-read.hcl
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

Depois cadastre o `keyholder-mcp` no seu cliente MCP com `BAO_ADDR`, `BAO_WRAPPING_TOKEN`, `KEYHOLDER_SCOPE=my-project` e `KEYHOLDER_ALLOW=curl`. Passo a passo: [Primeiros passos](https://mpaape.github.io/keyholder-mcp/pt-BR/getting-started/). Configuração no Claude Code, Cursor e Codex: [Clientes MCP](https://mpaape.github.io/keyholder-mcp/pt-BR/clients/).

**Prefere o navegador?** `keyholder-mcp console` abre uma página local onde você entra no cofre (token, usuário e senha, LDAP ou AppRole), guarda os valores do projeto pelo nome e emite a sessão do agente com a configuração do seu cliente já preenchida. Veja [Console](https://mpaape.github.io/keyholder-mcp/pt-BR/console/).

## Entregar um segredo no chat

Quando o agente precisa de um segredo que não está no cofre, não cole o valor na conversa. No Claude Code, digite `/kh pw-fake-typed-in-the-chat`: um hook de prompt guarda o valor no canto privado da sessão no cofre e bloqueia a linha, então o modelo nunca a recebe. O agente ganha uma referência `{{kh://<id>}}`, que funciona como qualquer outra e expira em uma hora. O hook, em `.claude/settings.json`:

```json
{
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [ { "type": "command", "command": "keyholder-mcp stash --hook" } ] }
    ]
  }
}
```

Linux, macOS e WSL. A linha continua sendo digitada no cliente de chat, então outros hooks de prompt instalados na máquina também a recebem; o `keyholder-mcp stash`, rodado num terminal, deixa o valor totalmente fora do cliente de chat. Veja o [tutorial](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/handover/) e os limites no [modelo de segurança](https://mpaape.github.io/keyholder-mcp/pt-BR/security/).

## Senhas que o programa pede

Nem todo programa aceita a senha como argumento. O `keyholder_run` entrega a cada um a credencial do jeito que ele pede:

| O programa pede | Campo | Exemplo |
| --- | --- | --- |
| por um auxiliar: ssh com senha ou com a frase de uma chave, `sudo -A`, git | `askpass` | `{"command":"ssh","args":["deploy@host","whoami"],"askpass":"{{vault://my-project/ssh/PASSWORD}}"}` |
| na entrada padrão: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` | `{"command":"sudo","args":["-S","-p","","id"],"stdin":"{{vault://my-project/sudo/PASSWORD}}\n"}` |
| no terminal e em nenhum outro lugar | `prompts` | `{"command":"ssh","args":["deploy@host","whoami"],"prompts":[{"prompt":"password:","answer":"{{vault://my-project/ssh/PASSWORD}}"}]}` |
| uma chave privada: ssh, scp, git por SSH | `ssh_keys` | `{"command":"ssh","args":["deploy@host","whoami"],"ssh_keys":["{{vault://my-project/ssh/PRIVATE_KEY}}"]}` |

Com `ssh_keys` a chave fica num ssh-agent iniciado para aquela execução e encerrado ao final; ela nunca vira arquivo. O [tutorial de logins](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/logins/) roda tudo isso contra um servidor SSH real, sudo, su e git.

## Seu gerenciador de senhas como cofre

Sem cofre? Uma variável indica o comando que imprime uma entrada do gerenciador que você já usa, e o agente usa as entradas por referência:

```bash
KEYHOLDER_PROVIDER_PASS='["pass","show","{key}"]'        # depois: {{ext://pass/work/github#1}}
KEYHOLDER_PROVIDER_OP='["op","read","op://{key}"]'       # depois: {{ext://op/Private/github/password}}
```

O mesmo vale para Bitwarden, as Chaves do macOS, o GNOME Keyring e os gerenciadores de segredos de nuvem: veja [Provedores](https://mpaape.github.io/keyholder-mcp/pt-BR/configuration/#provedores). O [tutorial](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/providers/) roda isso contra o `pass` de verdade.

## Credenciais de nuvem

Com o plugin de segredos da AWS ou do GCP do OpenBao, `credentials: ["aws:aws/creds/deploy"]` dá à AWS CLI uma chave criada para aquela execução e revogada quando ela termina; `gcp:` dá ao gcloud um arquivo com o token de acesso. Veja [Credenciais de nuvem](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/cloud/).

## Garantias e limites

- Os valores nunca passam pelas mensagens MCP; o comando executado os recebe, como em qualquer uso real de credencial.
- Os comandos rodam sem shell, só se estiverem em `KEYHOLDER_ALLOW`, e só com referências dentro de `KEYHOLDER_SCOPE`.
- `BAO_*`, `VAULT_*` e `KEYHOLDER_*` nunca chegam ao processo filho.
- O mascaramento cobre o valor e suas codificações comuns (base64, hexadecimal, URL), não toda transformação. Nunca libere shells ou interpretadores (`sh`, `bash`, `python`, `env`).
- Uma linha `/kh` nunca chega ao modelo; o cliente de chat e outros hooks de prompt da máquina a recebem.
- Não protege contra um agente hostil rodando com o seu próprio usuário do sistema.

Detalhes: [Modelo de segurança](https://mpaape.github.io/keyholder-mcp/pt-BR/security/).

## Comparação

Outros servidores MCP para OpenBao e Vault ([mcp-vault](https://github.com/Cloud-Temple/mcp-vault), [openbao-mcp](https://github.com/Knuckles-Team/openbao-mcp), o [vault-mcp-server](https://github.com/hashicorp/vault-mcp-server) da HashiCorp) dão ao agente tools para ler e administrar o cofre, então o modelo pode receber valores de segredos. O Keyholder não tem tool que leia um valor: o agente só usa as credenciais, por meio de comandos, e lê a saída mascarada. Lado a lado, com fontes: [Comparação](https://mpaape.github.io/keyholder-mcp/pt-BR/comparison/).

## Documentação

| Página | Conteúdo |
| --- | --- |
| [Primeiros passos](https://mpaape.github.io/keyholder-mcp/pt-BR/getting-started/) | Do zero a um agente usando uma credencial |
| [Console](https://mpaape.github.io/keyholder-mcp/pt-BR/console/) | A página no navegador para entrar, guardar valores e emitir sessões |
| [Tutoriais](https://mpaape.github.io/keyholder-mcp/pt-BR/tutorials/) | Início rápido, acesso temporário, proteções, mascaramento, entrega de um segredo no chat, logins (ssh, sudo, su, git), nuvem, cofre persistente; saídas reais |
| [Cofre persistente](https://mpaape.github.io/keyholder-mcp/pt-BR/server/) | OpenBao com dados em disco, TLS e destrancamento, para segredos reais |
| [Configuração](https://mpaape.github.io/keyholder-mcp/pt-BR/configuration/) | Cada variável, tool e campo |
| [Modelo de segurança](https://mpaape.github.io/keyholder-mcp/pt-BR/security/) | O que é protegido e o que não é |
| [Arquitetura](https://mpaape.github.io/keyholder-mcp/pt-BR/architecture/) | Componentes, fluxo de acesso, módulos |
| [Especificação](https://mpaape.github.io/keyholder-mcp/pt-BR/spec/) | Requisitos, decisões, critérios de aceite, roteiro |
| [Revisão de código](https://mpaape.github.io/keyholder-mcp/pt-BR/review/) | Regras do AurumCode de segurança, review e SOLID |

O inglês é a língua principal do repositório; esta é a versão secundária em português. As fontes do site estão em [`docs/`](docs/) (inglês) e [`docs/pt-BR/`](docs/pt-BR/) (português).

## Contribuir

Veja o [CONTRIBUTING.md](CONTRIBUTING.md#português). Todo pull request é revisado pelo [AurumCode](https://github.com/Mpaape/AurumCode) com as regras em [`.aurumcode/skills/`](.aurumcode/skills/). Falhas de segurança: [SECURITY.md](SECURITY.md#português).

## Licença

[MIT](LICENSE).
