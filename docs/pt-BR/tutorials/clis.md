# Tutorial: gh, AWS CLI e gcloud

## Objetivo

Ao final o agente terá chamado GitHub, AWS e Google Cloud pelas próprias ferramentas de linha de comando, com credenciais do cofre, e rodado os comandos que imprimem uma credencial, vendo um rótulo em cada vez. Você também verá os dois jeitos de uma credencial chegar a um comando sem referência, e o que o Keyholder faz com cada um.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/clis/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês. Ela roda num contêiner com gh 2.106.1, AWS CLI 2.43.3 e gcloud 594.0.1, instalados a partir de quem os publica. Os serviços são falsos e locais: moto para a AWS, e o servidor de eco do tutorial, com TLS, para as APIs do GitHub e do Google. Todos os valores são falsos.

## Como rodar

```bash
cargo run -p kh-tutorials -- run clis      # precisa do Docker
cargo run -p kh-tutorials -- check clis
```

Fonte, com o Dockerfile da imagem: [`tools/tutorials/src/tutorials/clis.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/clis.rs).

## O que escrever para cada ferramenta

| Ferramenta | Recebe a credencial | Você escreve no `keyholder_run` | Comandos que a imprimem, mascarados aqui |
| --- | --- | --- | --- |
| gh | `GH_TOKEN` (github.com) ou `GH_ENTERPRISE_TOKEN` (GitHub Enterprise) | `"env":{"GH_TOKEN":"{{vault://my-project/github/TOKEN}}"}` | `gh auth token`, `gh auth status --show-token` |
| AWS CLI | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | `"env":{...}` com as duas, ou `"credentials":["aws:aws/creds/<role>"]` para chaves criadas para a execução ([Credenciais de nuvem](cloud.md)) | `aws configure export-credentials` |
| gcloud | um arquivo de token em `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE` | `"files":{"CLOUDSDK_AUTH_ACCESS_TOKEN_FILE":"{{vault://my-project/gcp/ACCESS_TOKEN}}"}`, ou `"credentials":["gcp:<caminho>"]` | `gcloud auth print-access-token` |

`aws configure list` mostra os quatro últimos caracteres de cada chave, como a AWS CLI sempre faz.

## 1. gh

O gh chama a API com o token; a resposta da API e os comandos que imprimem o token mostram um rótulo.

```text
--8<-- "demo/tutorials/clis/expected/01-gh.txt"
```

## 2. A AWS CLI

```text
--8<-- "demo/tutorials/clis/expected/02-aws.txt"
```

## 3. gcloud

```text
--8<-- "demo/tutorials/clis/expected/03-gcloud.txt"
```

## 4. Credenciais que chegam a um comando sem referência

Três situações, nesta ordem:

1. O próprio ambiente do servidor tem um token, como a configuração de um cliente pode dar. O Keyholder não repassa as variáveis de credencial dessas ferramentas, então o comando não encontra nenhuma ([quais variáveis](../configuration.md#variaveis-de-credencial-que-o-servidor-herdou)).
2. **O limite:** a pessoa fez login no gh e na AWS CLI na máquina, fora do Keyholder. Esses valores não estão no cofre, o Keyholder não os conhece, e os comandos os imprimem.
3. A solução para isso: o servidor ganha diretórios de configuração próprios, e os comandos deixam de ver os logins da máquina ([como](../configuration.md#os-logins-da-propria-maquina)).

```text
--8<-- "demo/tutorials/clis/expected/04-inherited.txt"
```

## 5. Um valor que um comando salvou

`gh auth login` e `aws configure set` guardam em disco o valor do cofre, e uma execução posterior o lê de volta sem citar a referência. Ele continua aparecendo como rótulo: o Keyholder lembra de todo valor que as execuções resolveram e lê os valores guardados do projeto quando uma sessão começa, então isso vale também depois de reiniciar.

```text
--8<-- "demo/tutorials/clis/expected/05-saved.txt"
```
