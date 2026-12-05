# Tutorial: um cofre pessoal num comando

## Objetivo

Ao final você terá um cofre seu na sua máquina, duas API keys guardadas nele e um agente que as usou sem vê-las, sem nenhuma configuração de cofre. Depois a máquina "reinicia", e a próxima chamada do agente funciona sem você fazer nada.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/personal/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês. Todos os valores são falsos.

## Na sua máquina

```bash
keyholder-mcp setup                    # uma vez: cria o cofre e registra o Keyholder no Claude Code e no Codex
keyholder-mcp set OPENAI_API_KEY       # pede o valor sem mostrar
```

Reinicie o Claude Code. Peça ao agente o que você precisa: ele lista as chaves pelo nome e usa `{{vault://me/keys/OPENAI_API_KEY}}` nos comandos. Não há outra configuração.

| Comando | Faz |
| --- | --- |
| `keyholder-mcp setup` | Cria o cofre (uma vez) e registra o servidor; rodado de novo, mostra o estado do cofre |
| `keyholder-mcp set NOME` | Guarda um valor, pedido sem eco ou lido de um pipe; `trabalho/NOME` o põe no grupo `trabalho` |
| `keyholder-mcp ls` | As referências, nunca os valores |
| `keyholder-mcp rm NOME` | Remove um valor |
| `keyholder-mcp allow [CMD...]` | Mostra os comandos que o agente pode rodar, ou acrescenta; `--remove CMD` tira um |
| `keyholder-mcp console` | O mesmo no navegador, já com a sessão aberta |

## Como rodar

O tutorial precisa do `bao` no PATH (o `setup` baixa quando falta; o tutorial usa o que o CI instala) e do `curl`.

```bash
cargo run -p kh-tutorials -- run personal
cargo run -p kh-tutorials -- check personal
```

`KEYHOLDER_HOME` aponta para o diretório da própria execução, então o tutorial não mexe no seu cofre, e `--no-client` o mantém fora do seu Claude Code. Código: [`tools/tutorials/src/tutorials/personal.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/personal.rs).

## 1. Um comando cria o cofre

```text
--8<-- "demo/tutorials/personal/expected/01-setup.txt"
```

## 2. Guardar API keys

```text
--8<-- "demo/tutorials/personal/expected/02-keep.txt"
```

## 3. O agente as usa, sem configuração de cofre

```text
--8<-- "demo/tutorials/personal/expected/03-agent.txt"
```

## 4. Depois de reiniciar, nada a fazer

```text
--8<-- "demo/tutorials/personal/expected/04-restart.txt"
```

## O que ele montou

| Peça | Onde | O que é |
| --- | --- | --- |
| OpenBao | `bin/<versão>/bao` no diretório: a versão que o Keyholder fixa (2.7.3), baixada para Linux, macOS ou Windows e conferida com o SHA-256 escrito no Keyholder | O cofre, com armazenamento integrado em `data/`, ouvindo em `127.0.0.1:18200` (a próxima porta livre acima dela se essa estiver ocupada) |
| `keyholder.json` | O diretório, modo 0600 | A chave de desbloqueio, um token que só administra o projeto `me`, e os comandos permitidos |
| O token root | Lugar nenhum | Revogado no fim do `setup` |
| O token do agente | A memória do servidor | Criado a cada início, só lê e lista `me`, renovado enquanto o servidor roda, expira 7 dias depois que ele para |

O diretório é `KEYHOLDER_HOME`, por padrão `~/.local/share/keyholder` (`~/Library/Application Support/keyholder` no macOS, `%LOCALAPPDATA%\keyholder` no Windows). Com `BAO_ADDR` definido, o Keyholder usa aquele cofre, como antes.

## Atualizações

```bash
keyholder-mcp update
```

instala a última release do Keyholder no lugar da que você usa (conferida com o `SHA256SUMS` da release) e leva o OpenBao do cofre à versão que essa release fixa. Reinicie o Claude Code depois.

Cada release do Keyholder fixa uma versão do OpenBao, com o checksum de cada arquivo escrito no código. Quando fixa uma mais nova do que a que o cofre roda, ela a instala ao lado da antiga (`bin/2.7.3/bao`) e:

- `setup` e `update` param o cofre e o iniciam de novo com a nova versão na hora, depois removem o binário antigo (um cofre iniciado pelo Keyholder 0.8, que não escrevia arquivo de pid, é achado pela linha de comando);
- `set`, `ls` e `rm` a instalam, e o cofre passa a rodá-la no próximo início;
- o servidor MCP nunca baixa nada: inicia o cofre com o que está instalado, para nunca deixar um cliente esperando.

Um cofre nunca volta a um OpenBao mais antigo: um Keyholder que fixa uma versão anterior mantém o binário mais novo. Um `bao` seu, indicado por `KEYHOLDER_BAO` quando o cofre foi criado, nunca é trocado; o `setup` mostra a versão dele.

**O que protege, e o que não.** Suas chaves ficam fora do chat, do contexto do agente e dos arquivos dos seus projetos, e cifradas no disco. O `keyholder.json` as abre: quem usa o seu usuário na máquina consegue lê-lo, como consegue ler o seu `~/.ssh`. Não deixe um comando imprimi-lo; veja [Segurança](../security.md).
