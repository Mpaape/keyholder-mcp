# Tutorial: senhas de banco de dados

## Objetivo

Ao final o agente terá consultado um PostgreSQL de verdade duas vezes sem ver nenhuma senha: primeiro com uma que você guardou, depois com um usuário de banco que o OpenBao criou para aquela execução e apagou depois dela.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/database/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

O tutorial precisa de um servidor PostgreSQL, então roda num contêiner: o `kh-tutorials` constrói a imagem, sobe o contêiner e executa os casos lá dentro. Você precisa do Docker, além de `cargo` e `bao`.

```bash
cargo run -p kh-tutorials -- run database
cargo run -p kh-tutorials -- check database
```

Fonte, com o Dockerfile da imagem: [`tools/tutorials/src/tutorials/database.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/database.rs). Todas as senhas são falsas.

## 1. Uma senha guardada

O psql lê a senha de `PGPASSWORD`, então o placeholder vai em `env`. O MySQL recebe do mesmo jeito em `MYSQL_PWD`, ou de um arquivo de opções passado com `files`.

```text
--8<-- "demo/tutorials/database/expected/01-stored.txt"
```

## 2. Um usuário criado para a execução

O engine de banco de dados do OpenBao guarda o login do administrador e cria um usuário quando alguém pede. O agente referencia o caminho do engine para o nome do usuário e para a senha; os dois vêm da mesma resposta. O psql imprime com quem está conectado: o usuário desta execução, mostrado pela referência. Quando o psql termina, o Keyholder revoga o lease e o OpenBao apaga o usuário, o que a contagem antes e depois mostra.

```text
--8<-- "demo/tutorials/database/expected/02-per-run.txt"
```

A política da sessão precisa de `read` em `database/creds/readonly` e `update` em `sys/leases/revoke`; sem a segunda o usuário vive até o TTL, e a execução avisa em `notes`.
