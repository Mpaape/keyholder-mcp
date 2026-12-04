# Tutorial: o console

## Objetivo

Ao final você terá feito, pelo [console](../console.md), o que uma pessoa faz no cofre: entrado com usuário e senha, com AppRole e com um token, guardado e removido valores no projeto, e emitido uma sessão que um agente depois usou para chamar uma API. Também terá visto que nenhuma página mostrou uma senha ou um valor digitado nela.

Cada comando e cada saída abaixo vêm de uma execução real contra o OpenBao, gravada em `demo/tutorials/console/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês. O curl faz o papel do navegador: abre o endereço que o console mostrou e envia os mesmos formulários que uma pessoa preenche. `browser>` é o que foi digitado num formulário, com segredos pelo nome, e `page>` é a mensagem que a página seguinte mostrou.

## Como rodar

```bash
cargo run -p kh-tutorials -- run console
cargo run -p kh-tutorials -- check console
```

Fonte: [`tools/tutorials/src/tutorials/console.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/console.rs). Antes dos casos ele habilita os métodos `userpass` e `approle`, cria o usuário `ana` e o role `deploy-bot` com a política de [Entrar](../console.md#entrar) e inicia `keyholder-mcp console --port 18300 --no-browser`.

## 1. Entrar com usuário e senha

Uma senha errada é recusada com a resposta do cofre; a certa entra, e a página diz onde você está.

```text
--8<-- "demo/tutorials/console/expected/01-sign-in.txt"
```

## 2. Guardar valores

A página lista referências, nunca valores. O último comando, fora do console, mostra que o valor chegou ao cofre.

```text
--8<-- "demo/tutorials/console/expected/02-secrets.txt"
```

## 3. Emitir uma sessão

O console grava a política de leitura do projeto e entrega um token embrulhado, com a configuração do cliente. O console foi iniciado sem `BAO_ADDR`, então o endereço padrão dele é `https://127.0.0.1:8200`; a configuração traz o endereço digitado no login. Depois a pessoa sai, e só então o agente é iniciado: a sessão não depende do login do console. O agente lista o projeto e chama a API com o valor guardado no passo 2.

```text
--8<-- "demo/tutorials/console/expected/03-session.txt"
```

## 4. Entrar com AppRole e com um token

Sair revoga o token de um login; um token que você digitou fica como estava. No fim, todas as páginas que o console serviu nesta execução são vasculhadas atrás das senhas, do secret id e dos valores digitados nelas.

```text
--8<-- "demo/tutorials/console/expected/04-other-logins.txt"
```

O LDAP entra como usuário e senha, no método `ldap`; ele não roda aqui porque precisa de um servidor de diretório.
