# Tutorial: mascaramento e seu limite

## Objetivo

Ao final você vai ver o mascaramento funcionar num valor que a API devolve e no mesmo valor em base64, e ver exatamente onde ele deixa de funcionar.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/masking/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

```bash
cargo run -p kh-tutorials -- run masking
cargo run -p kh-tutorials -- check masking
```

Fonte: [`tools/tutorials/src/tutorials/masking.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/masking.rs).

## 1. Um valor refletido é mascarado

A API coloca o cabeçalho recebido na resposta. O agente lê a referência, não o valor.

```text
--8<-- "demo/tutorials/masking/expected/01-reflected.txt"
```

## 2. O valor em base64 também é mascarado

É comum um programa imprimir a credencial codificada: `curl -v -u usuário:senha` mostra o par em base64. O Keyholder esconde o valor como ele é e também em base64 (sozinho ou dentro de um texto maior), hexadecimal, codificação de URL e como texto JSON, além de cada linha de um valor de várias linhas, como uma chave privada. Aqui um interpretador codifica o token e o agente continua lendo o rótulo. (`python3` está liberado neste tutorial **só** para este caso e o próximo.)

```text
--8<-- "demo/tutorials/masking/expected/02-encoded.txt"
```

## 3. LIMITE: uma transformação que nenhuma máscara conhece

O interpretador imprime o valor de trás para frente e o agente o lê. Uma máscara só procura as formas que conhece; por isso a lista de comandos nunca deve incluir interpretadores ou shells (`sh`, `bash`, `python3`, `node`, `env`).

```text
--8<-- "demo/tutorials/masking/expected/03-limit.txt"
```
