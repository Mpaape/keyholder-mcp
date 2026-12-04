# Tutorial: login no cofre

## Objetivo

Um token embrulhado é um jeito de dar ao Keyholder a sessão dele. Ao final você terá aberto uma sessão com dois métodos de login no lugar dele: AppRole, com o secret id direto e embrulhado, e um usuário com senha.

Cada comando e cada saída abaixo vêm de uma execução real contra o OpenBao, gravada em `demo/tutorials/vault-logins/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês.

## Como rodar

```bash
cargo run -p kh-tutorials -- run vault-logins
cargo run -p kh-tutorials -- check vault-logins
```

Fonte: [`tools/tutorials/src/tutorials/vault_logins.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/vault_logins.rs).

## 1. AppRole

Uma role tem um id, que é um identificador, e secret ids, que são credenciais com validade própria. O Keyholder faz login com os dois e recebe um token de sessão com as políticas e o TTL da role.

```text
--8<-- "demo/tutorials/vault-logins/expected/01-approle.txt"
```

## 2. AppRole com o secret id embrulhado

O secret id pode viajar embrulhado, como um token: uso único, TTL curto. Passe-o em `BAO_WRAPPING_TOKEN` junto com `BAO_ROLE_ID`. O segundo uso falha, e é assim que uma interceptação aparece.

```text
--8<-- "demo/tutorials/vault-logins/expected/02-approle-wrapped.txt"
```

## 3. Um usuário e uma senha

`BAO_USERNAME` e `BAO_PASSWORD` fazem login pelo método `userpass`. Com `BAO_AUTH_MOUNT=ldap`, as mesmas duas variáveis fazem login por LDAP. Uma senha errada é recusada pelo nome, e a senha não aparece em nenhuma mensagem.

```text
--8<-- "demo/tutorials/vault-logins/expected/03-userpass.txt"
```

## Os outros métodos

Uma role JWT (`BAO_ROLE` com `BAO_JWT` ou `BAO_JWT_FILE`), uma service account do Kubernetes (o mesmo, com `BAO_AUTH_MOUNT=kubernetes`) e um certificado TLS de cliente (`BAO_AUTH_METHOD=cert`) fazem o mesmo tipo de chamada de login. Eles são cobertos pelos testes unitários contra um cofre falso, não por uma execução contra um provedor de identidade real. Todas as variáveis estão em [Configuração](../configuration.md#login-no-cofre).
