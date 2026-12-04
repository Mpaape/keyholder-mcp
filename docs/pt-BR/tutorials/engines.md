# Tutorial: segredos criados na hora do uso

## Objetivo

Algumas credenciais nem deveriam ficar guardadas: um código de uso único muda a cada trinta segundos, e um certificado é melhor quando é emitido para a tarefa. Ao final o agente terá usado os dois por referência, cada um criado pelo OpenBao no momento da execução.

Cada comando e cada saída abaixo vêm de uma execução real contra o OpenBao, gravada em `demo/tutorials/engines/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

```bash
cargo run -p kh-tutorials -- run engines       # precisa de bao, curl, openssl e cargo
cargo run -p kh-tutorials -- check engines
```

Fonte: [`tools/tutorials/src/tutorials/engines.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/engines.rs). O agente pode usar os dois caminhos porque eles estão em `KEYHOLDER_DYNAMIC=totp/code/my-app,pki/issue/agent`.

## 1. Um código de uso único

O engine TOTP do OpenBao guarda a semente de um segundo fator e entrega o código do momento. O agente escreve `{{bao://totp/code/my-app#code}}`; ele nunca vê a semente, e o código que usou é mascarado. O `keyholder_list` mostra o caminho e como usar.

```text
--8<-- "demo/tutorials/engines/expected/01-one-time-code.txt"
```

## 2. Um certificado para um nome

O engine PKI emite um certificado quando alguém pede, para o nome do pedido. Os parâmetros vão depois do caminho, como numa URL: `?common_name=svc.example.test&ttl=10m`. Com parâmetros, o Keyholder pede ao engine que crie o segredo; `#certificate` e `#private_key` do mesmo caminho e dos mesmos parâmetros vêm da mesma resposta, e o lease é revogado quando o comando termina.

```text
--8<-- "demo/tutorials/engines/expected/02-certificate.txt"
```

## Outros engines

Qualquer caminho de um engine funciona do mesmo jeito depois de entrar em `KEYHOLDER_DYNAMIC`: um usuário de banco criado para a execução (`{{bao://database/creds/readonly#username}}` e `#password`, mostrado contra um PostgreSQL real em [Senhas de banco de dados](database.md)), uma chave SSH assinada (`{{bao://ssh/sign/deploy?public_key=...#signed_key}}`), credenciais de nuvem ([Credenciais de nuvem](cloud.md)). A linha de SSH é a única dessas que não roda no CI deste projeto. A sintaxe está em [Configuração](../configuration.md#credenciais-dinamicas).
