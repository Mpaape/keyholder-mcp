# Tutorial: acesso temporário

## Objetivo

Ao final você vai ver que um token embrulhado funciona uma vez, que a sessão termina quando o token expira que o servidor falha de forma previsível sem token e que, quando um token expira, o OpenBao revoga tudo o que ele criou.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/access/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

```bash
cargo run -p kh-tutorials -- run access
cargo run -p kh-tutorials -- check access
```

Fonte: [`tools/tutorials/src/tutorials/access.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/access.rs).

## 1. Um token embrulhado abre uma sessão

O primeiro servidor desembrulha o token. A segunda partida com o mesmo valor falha: o cofre recusa desembrulhar de novo. Um token embrulhado que vaza depois de usado não vale nada, e um token interceptado antes do uso aparece como esta falha.

```text
--8<-- "demo/tutorials/access/expected/01-single-use.txt"
```

## 2. Um token de 5 segundos expira no meio da sessão

Uma sessão: a primeira chamada funciona, `+wait=7s` pausa, `keyholder_status` informa a expiração e a chamada seguinte é recusada com uma mensagem que diz ao agente o que fazer.

```text
--8<-- "demo/tutorials/access/expected/02-expiry.txt"
```

## 3. Sem token

O servidor sobe mesmo assim, para o agente chamar `keyholder_status` e entender por que nada funciona. As outras tools recusam.

```text
--8<-- "demo/tutorials/access/expected/03-no-token.txt"
```

## 4. A expiração revoga o que o token criou

O Keyholder revoga os leases de uma execução quando o comando termina. Se essa limpeza não acontecer, porque o servidor foi encerrado à força ou a máquina caiu, a própria expiração do token os remove. Aqui um token de 5 segundos emite um certificado cujo lease duraria 1 hora; quando o token expira, o lease vai junto. O certificado vem do motor PKI do OpenBao, então o caso não depende de serviço externo.

```text
--8<-- "demo/tutorials/access/expected/04-lease-expiry.txt"
```
