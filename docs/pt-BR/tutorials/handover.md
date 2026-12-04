# Tutorial: entregar um segredo no chat

## Objetivo

Ao final você vai ver um valor digitado no chat como `/kh <valor>` chegar a uma API sem chegar ao modelo: o hook de prompt o guarda no canto da própria sessão no cofre, o agente o usa por uma referência `kh://`, e ele expira, fica privado à sessão e nunca escapa.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/handover/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

**Quem faz o papel do cliente de chat.** `khcall '+typed=<linha>'` é o usuário digitando uma linha no chat: ele roda o hook de prompt (`keyholder-mcp stash --hook`) com essa linha, exatamente como o Claude Code faz, e imprime o que a tela do usuário mostraria. `kh://LAST` num argumento seguinte representa a referência com que essa linha foi guardada, nova a cada execução. O valor digitado é falso, como todo valor dos tutoriais.

## Como rodar

```bash
cargo run -p kh-tutorials -- run handover
cargo run -p kh-tutorials -- check handover
```

Fonte: [`tools/tutorials/src/tutorials/handover.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/handover.rs). Precisa de Linux, macOS ou WSL, como o `/kh`.

## 1. O usuário entrega um valor, o agente usa por referência

O usuário digita `/kh pw-fake-typed-in-the-chat`. O hook responde na tela do usuário e a linha para ali. O `keyholder_list` passa a mostrar o valor em `temporary`, pelo nome e pelo tempo restante. O agente põe `{{kh://<id>}}` num cabeçalho; a API de teste recebe o valor digitado e o agente lê `[hidden:kh://<id>]`. As linhas de auditoria no stderr trazem a referência, nunca o valor.

```text
--8<-- "demo/tutorials/handover/expected/01-give.txt"
```

## 2. O valor expira

Com `KEYHOLDER_TEMP_TTL=3s`, cinco segundos depois a referência não resolve mais e o `keyholder_list` não a mostra mais. O erro diz ao agente o que pedir ao usuário. O padrão é `1h`.

```text
--8<-- "demo/tutorials/handover/expected/02-expiry.txt"
```

## 3. O valor pertence à sessão dele

O valor fica no cubbyhole do token da própria sessão. Uma segunda sessão, aberta com outro token da mesma política, não o lista e não consegue usar a referência: o OpenBao dá a cada token um cubbyhole que nenhum outro token lê.

```text
--8<-- "demo/tutorials/handover/expected/03-private.txt"
```

## 4. Outras linhas passam, e uma linha `/kh` nunca passa

Um prompt comum vai para o modelo como foi digitado. `/kh` sem valor é segurado com uma dica. E quando nenhuma sessão pode receber o valor (aqui o hook roda para um projeto sem agente em execução), a linha é bloqueada mesmo assim: a resposta do hook é uma decisão `block`, e o valor não está nela.

```text
--8<-- "demo/tutorials/handover/expected/04-other-lines.txt"
```

## O que isto não mostra

O tutorial roda o hook do jeito que o Claude Code roda, mas não é o Claude Code. Os limites que vêm do cliente de chat estão no [modelo de segurança](../security.md#um-segredo-digitado-no-chat-kh): o próprio cliente e outros hooks de prompt instalados na máquina recebem a linha digitada, e o `keyholder-mcp stash` num terminal é o caminho para evitá-los.
