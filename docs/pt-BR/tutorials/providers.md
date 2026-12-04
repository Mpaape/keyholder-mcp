# Tutorial: um gerenciador de senhas como cofre

## Objetivo

Você já guarda senhas num gerenciador de senhas. Ao final o agente terá usado duas entradas dele por referência, com uma linha de configuração e sem nenhum cofre rodando.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/providers/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês. O gerenciador é o [`pass`](https://www.passwordstore.org/) de verdade, o gerenciador de senhas padrão do Unix, sobre o GnuPG.

## Como rodar

O tutorial precisa de uma chave GnuPG e de um repositório de senhas próprios, então roda num contêiner. Você precisa do Docker, além de `cargo` e `bao`.

```bash
cargo run -p kh-tutorials -- run providers
cargo run -p kh-tutorials -- check providers
```

Fonte, com o Dockerfile da imagem: [`tools/tutorials/src/tutorials/providers.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/providers.rs). Todos os valores são falsos.

## 1. Uma entrada, pelo nome

Um provedor é uma variável: o nome dele e o comando que imprime uma entrada, com `{key}` onde vai o nome da entrada. O agente escreve `{{ext://pass/work/api}}`; o Keyholder roda `pass show work/api`, sem shell, na hora em que o comando executa. `#1` pega a primeira linha da entrada, que é onde o `pass` guarda a senha.

O `keyholder_list` mostra o nome do provedor, não as entradas: você diz ao agente qual entrada usar.

```text
--8<-- "demo/tutorials/providers/expected/01-entry.txt"
```

## 2. Um campo de uma entrada em JSON

Muitas ferramentas imprimem a entrada como um objeto JSON. `#campo` pega um campo, então o usuário e a senha podem vir da mesma entrada.

```text
--8<-- "demo/tutorials/providers/expected/02-field.txt"
```

## 3. O que não existe

Uma entrada que o gerenciador não tem, um provedor que ninguém definiu e uma referência `vault://` sem cofre: cada uma é recusada pelo nome, e nada do que a ferramenta imprimiu chega ao agente.

```text
--8<-- "demo/tutorials/providers/expected/03-missing.txt"
```

## Outros cofres

A mesma linha serve para qualquer cofre com ferramenta de linha de comando: veja [Provedores](../configuration.md#provedores) para 1Password, Bitwarden, as Chaves do macOS, gerenciadores de segredos de nuvem e outros. Um cofre e provedores podem ser usados juntos: `vault://`, `bao://` e `kh://` vão para o OpenBao, `ext://` para o provedor.
