# Console

`keyholder-mcp console` abre uma página no navegador para o que você faria com a linha de comando `bao`: entrar no cofre, guardar valores no projeto, dar uma sessão ao agente e entregar um valor a um agente que está rodando. Ele é para você, a pessoa no cofre; o agente nunca o usa.

```bash
keyholder-mcp console
```

Ele mostra um endereço e o abre no navegador:

```text
Keyholder console: http://127.0.0.1:<porta>/?k=<chave>
Open it in your browser. Ctrl-C stops the console and signs you out.
```

Os valores iniciais do formulário de login vêm das mesmas variáveis do servidor: `BAO_ADDR`, `KEYHOLDER_SCOPE`, `KEYHOLDER_KV_MOUNT`, `KEYHOLDER_ALLOW`, e `BAO_CACERT` e as outras configurações de TLS para a conexão. `--port N` escolhe a porta (qualquer uma livre por padrão) e `--no-browser` só mostra o endereço. As páginas estão em inglês e português do Brasil, conforme o navegador, com um link para trocar.

O [tutorial do console](tutorials/console.md) roda cada passo abaixo contra um OpenBao real.

## Entrar

| Método | Você digita | No cofre |
| --- | --- | --- |
| Token | um token | qualquer token, por exemplo o `root-dev` do servidor dev |
| Usuário e senha | usuário e senha | o método `userpass` |
| LDAP | usuário e senha | o método `ldap` |
| AppRole | role id e secret id | o método `approle` |

Cada método tem um campo **caminho do login** para um método habilitado fora do caminho padrão. Para entrar pelo navegador (OIDC) ou por outro método, use a interface web do próprio cofre, em `/ui/` do endereço dele, e entre no console com um token de lá.

A conta precisa gravar os segredos do projeto, gravar uma política e criar tokens sem pai (`create-orphan`), para a sessão do agente sobreviver ao login do console. Uma política para isso, com `my-project` como projeto:

```hcl
path "secret/data/my-project/*" { capabilities = ["create", "read", "update", "delete"] }
path "secret/metadata/my-project" { capabilities = ["list"] }
path "secret/metadata/my-project/*" { capabilities = ["list", "read", "delete"] }
path "sys/policies/acl/my-project-read" { capabilities = ["create", "update", "read"] }
path "auth/token/create-orphan" { capabilities = ["create", "update", "sudo"] }
```

O token fica na memória do console. Um token que o console obteve fazendo login é revogado quando você sai ou para o console; um token que você digitou é seu, e o console o deixa como estava.

## Guardar valores

A página lista os segredos do projeto pela referência, `{{vault://my-project/dev/API_TOKEN}}`, nunca pelo valor. Para guardar um, diga onde dentro do projeto (`dev`, `prod/db`), um nome e o valor. O valor vai para o cofre e não é mostrado de novo; um valor com o mesmo nome é substituído, e os outros nomes daquele segredo são mantidos. **Remover** apaga um nome, e o segredo junto quando era o último.

## Emitir uma sessão

**Emitir a sessão** faz num passo o que o [Começando](getting-started.md) faz com o `bao`:

1. grava uma política que só lê e lista este projeto (por padrão `<projeto>-read`);
2. cria um token com essa política, e outras que você listar, durando o tempo que você escolher (`8h` por padrão);
3. mostra o token **embrulhado**, uma vez: ele funciona uma vez, em até 15 minutos.

O token é órfão: sair do console, pará-lo ou o fim do seu próprio login não encerra a sessão do agente; só o tempo dela, ou revogá-la no cofre.

Abaixo do token a página traz a configuração para Claude Code, Cursor e Codex, com o endereço do cofre, o projeto e os comandos permitidos já preenchidos. A configuração lê o token do ambiente, então nenhum arquivo o guarda: coloque a linha `export` no terminal que inicia o seu cliente e inicie-o. Para renovar o acesso depois, emita uma nova sessão e reinicie o cliente.

## Entregar um valor a um agente rodando

O mesmo que digitar `/kh <valor>` no Claude Code, para qualquer cliente: o valor vai para o servidor Keyholder do diretório de projeto que você informar, que o guarda na sessão e devolve uma referência `{{kh://id}}` para você passar ao agente. Linux, macOS e WSL, como o `/kh`; como o valor é guardado e quando expira: [Configuração](configuration.md#kh-um-segredo-entregue-no-chat).

## Como ele só atende o seu navegador

O console é uma página local que grava no seu cofre, então só responde ao seu navegador:

- escuta só em `127.0.0.1`;
- a chave do endereço mostrado é trocada por um cookie (`HttpOnly`, `SameSite=Strict`) desta execução; outro navegador ou página sem ele recebe HTTP 403;
- um pedido que nomeia outro host é recusado, então um site que resolve o próprio nome para `127.0.0.1` não o alcança;
- todo formulário carrega um token desta execução, e um formulário enviado de outra origem é recusado;
- toda resposta é `Cache-Control: no-store`, com uma `Content-Security-Policy` que não carrega nada de fora e proíbe moldura.

Nenhuma página traz um valor de volta: o tutorial procura em todas as páginas que o console serviu as senhas, os secret ids e os valores digitados nele, e não encontra nenhum. O único segredo que uma página mostra é o token embrulhado de uma sessão que você acabou de emitir, uma vez.

As páginas são formulários HTML simples, sem script: cada campo tem rótulo e uma descrição ligada a ele, as mensagens são anunciadas a leitores de tela, e tudo funciona pelo teclado.
