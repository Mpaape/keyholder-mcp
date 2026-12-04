# Tutorial: o HashiCorp Vault como cofre

## Objetivo

O OpenBao nasceu como um fork do HashiCorp Vault, e os dois falam a mesma API HTTP. Ao final você terá visto o Keyholder fazer as mesmas três coisas contra um Vault de verdade: usar um segredo guardado, guardar um valor entregue no chat e receber um certificado criado para uma execução.

Cada comando e cada saída abaixo vêm de uma execução real contra o HashiCorp Vault 2.2.2, na imagem oficial dele, gravada em `demo/tutorials/hashicorp-vault/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

```bash
cargo run -p kh-tutorials -- run hashicorp-vault      # precisa de Docker, bao, curl, openssl e cargo
cargo run -p kh-tutorials -- check hashicorp-vault
```

Fonte: [`tools/tutorials/src/tutorials/hashicorp_vault.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/hashicorp_vault.rs). O lado do humano usa a linha de comando `bao` aqui também: ela conversa com um servidor Vault do mesmo jeito. O Keyholder lê `VAULT_ADDR`, `VAULT_TOKEN` e as outras variáveis `VAULT_` quando as `BAO_` não estão definidas.

## 1. Um segredo guardado

O `server_version` no status é o do próprio Vault.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/01-secret.txt"
```

## 2. Um valor entregue no chat

O `/kh` guarda o valor no cubbyhole do token da sessão, que o Vault também tem.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/02-handover.txt"
```

## 3. Um certificado para uma execução

O engine PKI do Vault emite o certificado para o nome da referência, e o lease é revogado quando o comando termina.

```text
--8<-- "demo/tutorials/hashicorp-vault/expected/03-certificate.txt"
```

## O que muda

Nada na configuração do Keyholder. Mudam os engines e os métodos de login que cada servidor traz: o Vault tem LDAP e os engines de nuvem embutidos, o OpenBao os recebe como plugins. O Vault está sob a Business Source License; este projeto só roda a imagem oficial dele num teste.
