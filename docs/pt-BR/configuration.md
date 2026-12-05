# Configuração

O `keyholder-mcp` não tem arquivo de configuração nem flags além de `-version`. Tudo vem de variáveis de ambiente definidas pelo cliente MCP que o inicia. Dois subcomandos ficam no mesmo binário: [`exec`](#exec-um-servico-com-os-segredos-no-ambiente) e [`stash`](#keyholder-mcp-stash).

## Variáveis de ambiente

| Variável | Padrão | Significado |
| --- | --- | --- |
| `BAO_ADDR` | `https://127.0.0.1:8200` | Endereço do cofre |
| `BAO_WRAPPING_TOKEN` | — | Token embrulhado, de uso único. **Preferido.** Desembrulhado uma vez ao iniciar |
| `BAO_TOKEN` | — | Token comum. Aceito para testes locais; prefira o embrulhado |
| `KEYHOLDER_HOME` | `$XDG_DATA_HOME/keyholder`, senão `~/.local/share/keyholder`; `~/Library/Application Support/keyholder` no macOS; `%LOCALAPPDATA%\keyholder` no Windows | O diretório do cofre pessoal ([tutorial](tutorials/personal.md)). Com `BAO_ADDR` vazio e um cofre criado ali pelo `keyholder-mcp setup`, o servidor o inicia e destranca, usa um token que só lê o projeto `me`, e tira dele `KEYHOLDER_SCOPE` e `KEYHOLDER_ALLOW` quando não estão definidos |
| `KEYHOLDER_BAO` | — | Um `bao` seu para um novo cofre pessoal, no lugar do OpenBao que o Keyholder instala e atualiza. O Keyholder nunca o troca |
| `KEYHOLDER_KV_MOUNT` | `secret` | Mount do KV **v2** que guarda os segredos |
| `KEYHOLDER_SCOPE` | vazio (tudo) | Prefixo de caminho do projeto. Referências fora dele são recusadas e não aparecem na listagem. Vazio gera um aviso no log |
| `KEYHOLDER_ALLOW` | vazio (nada) | Comandos que o agente pode rodar, separados por vírgula, pelo nome exato: `curl,aws,gcloud` |
| `KEYHOLDER_DYNAMIC` | vazio (nenhum) | Caminhos do OpenBao de [segredos dinâmicos](#credenciais-dinamicas) que o agente pode usar, separados por vírgula, pelo caminho exato: `aws/creds/deploy,gcp/roleset/viewer/token` |
| `KEYHOLDER_TIMEOUT` | `5m` | Tempo máximo por execução, uma duração |
| `KEYHOLDER_TEMP_TTL` | `1h` | Por quanto tempo fica guardado um valor entregue com [`/kh`](#kh-um-segredo-entregue-no-chat), uma duração |
| `KEYHOLDER_PROVIDER_<NOME>` | — | Um [provedor](#provedores): o comando que imprime uma entrada de um cofre fora do OpenBao, como lista JSON com `{key}` |

Uma duração é um número com uma unidade. As unidades são `ms`, `s`, `m` e `h`, e podem ser combinadas: `30s`, `2m`, `1h30m`.

O cliente do cofre lê estas variáveis da CLI `bao`, cada uma com a grafia `VAULT_` como alternativa (`VAULT_ADDR`, `VAULT_CACERT`...):

| Variável | Significado |
| --- | --- |
| `BAO_ADDR`, `BAO_WRAPPING_TOKEN`, `BAO_TOKEN` | Endereço e token, como acima |
| `BAO_NAMESPACE` | Namespace enviado em toda requisição |
| `BAO_CACERT`, `BAO_CAPATH` | Um arquivo de certificado de CA, ou um diretório deles, em PEM. Quando definidos, só essa CA é confiável; sem eles vale o repositório de certificados do sistema operacional |
| `BAO_CLIENT_CERT`, `BAO_CLIENT_KEY` | Certificado de cliente e a chave dele, em PEM, para um cofre que exige um |
| `BAO_SKIP_VERIFY` | `1`, `t` ou `true` desliga a verificação do certificado. Só para testes locais |
| `BAO_CLIENT_TIMEOUT` | Tempo limite de cada requisição ao cofre, uma duração ou um número de segundos. Padrão `60s` |

Outras variáveis da CLI `bao` (por exemplo `BAO_TLS_SERVER_NAME`, `BAO_MAX_RETRIES`) não são lidas. Um cofre num endereço de loopback nunca é acessado por um proxy vindo do ambiente.

Ao iniciar, o servidor remove `BAO_WRAPPING_TOKEN`, `BAO_TOKEN` e `VAULT_TOKEN` do próprio ambiente, e todo processo filho recebe um ambiente sem `BAO_*`, `VAULT_*` e `KEYHOLDER_*`.

> [!CAUTION]
> **Nunca libere shells ou interpretadores**
>
> `KEYHOLDER_ALLOW` não pode ter `sh`, `bash`, `zsh`, `cmd`, `powershell`, `python`, `python3`, `node`, `env`, `printenv` nem nada que execute código recebido. Com eles o agente consegue imprimir ou codificar um segredo; veja [Mascaramento e seu limite](tutorials/masking.md).

## Referências

Uma referência aponta para um campo de um segredo no KV:

```text
vault://my-project/dev/API_TOKEN
        └─ caminho ──┘ └─chave─┘
```

- **caminho**: o caminho do segredo dentro do mount (`secret/my-project/dev` → `my-project/dev`).
- **chave**: o campo dentro do segredo.
- Os segmentos usam `A-Z a-z 0-9 _ . @ -`; segmento vazio, `.` e `..` são recusados.
- O valor precisa ser texto.

No `keyholder_run`, a referência vai dentro de um placeholder, `{{vault://caminho/CHAVE}}`, em qualquer ponto de um argumento, do valor de uma variável ou do valor de um arquivo. Cabem vários placeholders numa mesma string.

Uma referência **dinâmica** aponta para um campo de um segredo que o OpenBao cria quando ele é lido, como uma credencial da AWS:

```text
bao://aws/creds/deploy#access_key
      └── caminho ──┘ └─ campo ─┘
```

O caminho é relativo à raiz do OpenBao, não ao mount do KV, e precisa estar em `KEYHOLDER_DYNAMIC`. Numa execução cada caminho é lido uma vez, então `#access_key` e `#secret_key` vêm da mesma credencial. Veja [Credenciais dinâmicas](#credenciais-dinamicas).

Uma referência **externa** aponta para uma entrada de um [provedor](#provedores), um cofre fora do OpenBao:

```text
ext://pass/work/github#1
      └ provedor ┘└ entrada ┘ └ linha ou campo, opcional
```

Uma referência **temporária** aponta para um valor que o usuário entregou no chat:

```text
kh://k7f3a9qd
     └─ id ─┘
```

O Keyholder cria o id quando guarda o valor. A referência pertence à sessão que a recebeu: não passa pelo `KEYHOLDER_SCOPE`, nenhuma outra sessão consegue usá-la, e ela expira. Veja [`/kh`](#kh-um-segredo-entregue-no-chat).

## Tools

### `keyholder_status`

Sem entrada. Saída:

| Campo | Significado |
| --- | --- |
| `addr` | Endereço do cofre |
| `initialized`, `sealed`, `server_version` | De `sys/health` |
| `kv_mount`, `scope` | A configuração em uso |
| `token_ttl_seconds`, `token_expire_time` | Tempo de vida restante do token da sessão |
| `token_renewable`, `token_policies` | Da consulta ao token |
| `session_error` | Por que não há sessão utilizável: sem token, desembrulho recusado, expirado ou sem permissão para consultar a si mesmo |

Nunca devolve o token nem o accessor.

### `keyholder_list`

Sem entrada. Saída: `scope`, `entries` (cada uma com `ref` e `version`), `dynamic` (cada caminho dinâmico permitido com uma dica `use`, por exemplo `credentials: ["aws:aws/creds/deploy"]`; a listagem nunca o lê), `temporary` (cada valor que o usuário entregou com [`/kh`](#kh-um-segredo-entregue-no-chat) e que ainda não expirou, como `{"ref": "kh://<id>", "expires_in_seconds": N}`; só nomes, nunca valores) e um `note` para o agente. `dynamic` e `temporary` não aparecem quando vazios. Percorre o escopo (até 500 entradas), lendo cada segredo para saber os nomes dos campos e descartando os valores.

### `keyholder_run`

Entrada:

| Campo | Tipo | Significado |
| --- | --- | --- |
| `command` | texto | Nome de um comando permitido. Sem caminho, sem placeholder |
| `args` | lista de textos | Argumentos; podem conter `{{vault://...}}`, `{{bao://...}}` e `{{kh://...}}` |
| `env` | mapa | Variáveis extras para o filho; os valores podem conter placeholders. Nomes `BAO_*`, `VAULT_*`, `KEYHOLDER_*` são recusados |
| `files` | mapa | Variáveis que recebem o **caminho** de um arquivo temporário com o valor (modo 0600, apagado depois da execução), para ferramentas que leem a credencial de um arquivo; `{{file:VAR}}` em `args` ou `env` é esse caminho |
| `credentials` | lista de textos | Credenciais de nuvem no formato que cada CLI espera: `aws:<caminho>` ou `gcp:<caminho>`. Veja [Credenciais dinâmicas](#credenciais-dinamicas) |
| `stdin` | texto | Texto para a entrada padrão do comando; pode conter placeholders. Para programas que leem a senha dali: `docker login --password-stdin`, `sudo -S`, `su`. Termine com `\n` quando o programa lê uma linha |
| `askpass` | texto ou lista | A resposta para um programa que pede a senha por um auxiliar: ssh (senha ou frase de uma chave), `sudo -A`, git. Um texto responde a toda pergunta. Uma lista responde por uma palavra da pergunta, em maiúsculas ou minúsculas: `[{"prompt":"Username","answer":"ci-bot"},{"prompt":"Password","answer":"{{vault://my-project/git/TOKEN}}"}]` |
| `prompts` | lista | Respostas para um programa que pergunta no terminal e em nenhum outro lugar: `[{"prompt":"assword","answer":"{{vault://my-project/db/PASSWORD}}"}]`. O comando roda num terminal próprio; quando a saída mostra a palavra de `prompt`, em maiúsculas ou minúsculas, a resposta é digitada, seguida de Enter. Uma resposta com placeholder só é digitada depois que o programa desliga o eco do terminal, como os programas fazem antes de ler uma senha; se não desligar, a execução termina e nada é digitado. Uma pergunta que volta depois de respondida também encerra a execução. stdout e stderr voltam juntos, como `stdout`. Não combina com `stdin`. Linux, macOS e WSL |
| `ssh_keys` | lista de textos | Chaves privadas, como placeholders, carregadas num ssh-agent que o Keyholder inicia para esta execução e encerra ao final. ssh, scp, rsync e git por SSH usam a chave por `SSH_AUTH_SOCK`; ela nunca vira arquivo. A frase da chave vai em `askpass`. Linux, macOS e WSL; precisa de `ssh-agent` e `ssh-add` |

Saída:

| Campo | Significado |
| --- | --- |
| `exit_code` | Código de saída do filho |
| `stdout`, `stderr` | Até 64 KiB cada, com todo valor resolvido trocado por `[hidden:<referência>]`: o valor como ele é e também em base64, hexadecimal, codificação de URL e como texto JSON. A saída é mascarada primeiro e cortada depois, então um valor no ponto do corte nunca aparece pela metade |
| `refs_used` | Referências resolvidas nesta execução |
| `truncated` | A saída passou de 64 KiB |
| `timed_out` | A execução atingiu `KEYHOLDER_TIMEOUT` |
| `notes` | O que aconteceu depois da execução, por exemplo `revoked 1 dynamic credential lease(s) after the run` |

O comando roda **sem shell**: `exec` com a lista de argumentos, e stdin no dispositivo nulo quando `stdin` não é informado. Com `askpass`, o Keyholder aponta `SSH_ASKPASS`, `SUDO_ASKPASS` e `GIT_ASKPASS` para um auxiliar da execução, que imprime a resposta; o [tutorial de logins](tutorials/logins.md) mostra cada caso com os programas reais. Quando a execução atinge `KEYHOLDER_TIMEOUT`, o comando e todo processo que ele iniciou são encerrados. Pipes, redirecionamentos e `$VAR` não são interpretados, e caracteres especiais dentro de um segredo nunca viram código.

### Variáveis de credencial que o servidor herdou

O comando herda o ambiente do servidor, menos as variáveis do próprio cofre e estas, que guardam uma credencial de uma ferramenta de linha de comando: `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN`, `GITHUB_ENTERPRISE_TOKEN`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_SESSION_TOKEN`, `AWS_SECURITY_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`, `GOOGLE_OAUTH_ACCESS_TOKEN`, `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE`, `CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE`. O Keyholder não conhece os valores delas, então uma ferramenta que os imprime (`gh auth token`, `aws configure export-credentials`) os mostraria; uma execução só as recebe do próprio pedido, como referências. Configurações que não são segredo, como `AWS_REGION`, `AWS_PROFILE` ou `GH_HOST`, passam.

### Os logins da própria máquina

Uma ferramenta também encontra um login que a pessoa fez na máquina, fora do Keyholder: `gh auth login`, `~/.aws/credentials`, `gcloud auth login`. Esses valores não estão no cofre e não são mascarados. Para mantê-los longe do agente, dê ao servidor MCP diretórios de configuração próprios na configuração do cliente:

| Ferramenta | Variáveis |
| --- | --- |
| gh | `GH_CONFIG_DIR` |
| AWS CLI | `AWS_SHARED_CREDENTIALS_FILE`, `AWS_CONFIG_FILE` |
| gcloud | `CLOUDSDK_CONFIG` |

O [tutorial das ferramentas de linha de comando](tutorials/clis.md) mostra os três casos com gh, AWS CLI e gcloud.

Erros (não permitido, fora do escopo, referência inexistente, acesso negado) voltam como erro da tool, com uma mensagem que o agente consegue usar, sem URLs nem corpo de resposta do cofre.

## Login no cofre

Um token embrulhado (`BAO_WRAPPING_TOKEN`) ou simples (`BAO_TOKEN`) é uma sessão que outra pessoa abriu. O Keyholder também pode abrir a própria, com um método de login do cofre. O primeiro grupo de variáveis definido decide o método:

| Variáveis | Método | Mount |
| --- | --- | --- |
| `BAO_ROLE_ID` e `BAO_SECRET_ID` | AppRole | `approle` |
| `BAO_ROLE_ID` e `BAO_WRAPPING_TOKEN` | AppRole, com o secret id embrulhado: uso único | `approle` |
| `BAO_USERNAME` e `BAO_PASSWORD` | userpass; LDAP com `BAO_AUTH_MOUNT=ldap` | `userpass` |
| `BAO_ROLE` e `BAO_JWT` ou `BAO_JWT_FILE` | JWT; uma service account do Kubernetes com `BAO_AUTH_MOUNT=kubernetes` e `BAO_JWT_FILE` no token montado | `jwt` |
| `BAO_AUTH_METHOD=cert`, com `BAO_CLIENT_CERT` e `BAO_CLIENT_KEY` | Certificado TLS de cliente; `BAO_ROLE` indica a role do certificado, se houver | `cert` |

`BAO_AUTH_MOUNT` indica o mount de autenticação quando ele não é o da tabela. A sessão dura o que o cofre concede àquele login. `BAO_SECRET_ID`, `BAO_PASSWORD` e `BAO_JWT` são removidas do ambiente do servidor na inicialização, como as variáveis de token, e cada uma tem a grafia `VAULT_`. O [tutorial de login no cofre](tutorials/vault-logins.md) roda AppRole e userpass contra um OpenBao real; os métodos JWT, Kubernetes e certificado são cobertos só por testes unitários.

## Provedores

Um provedor é um cofre fora do OpenBao que tem ferramenta de linha de comando: um gerenciador de senhas, as chaves do sistema operacional, um gerenciador de segredos de nuvem. Você o define com uma variável, `KEYHOLDER_PROVIDER_<NOME>`, cujo valor é o comando que imprime uma entrada, como lista JSON, com `{key}` onde vai o nome da entrada:

```bash
KEYHOLDER_PROVIDER_PASS='["pass","show","{key}"]'
```

O agente então escreve `{{ext://pass/work/github}}` onde vai um placeholder. Quando o comando executa, o Keyholder inicia `pass show work/github`, sem shell, e usa o que ele imprime como valor, sem a quebra de linha final. O agente escolhe a entrada, nunca o comando. O valor é mascarado na saída como qualquer outro.

- `#<número>` no fim da referência pega aquela linha da saída: `{{ext://pass/work/github#1}}` é a primeira linha, onde o `pass` guarda a senha.
- `#<nome>` pega aquele campo quando a saída é um objeto JSON: `{{ext://bw/db#password}}`.
- O nome do provedor é o sufixo da variável em minúsculas. O nome da entrada segue as regras do caminho de uma [referência](#referencias).
- O comando roda com o ambiente do servidor, então a ferramenta encontra a própria sessão (`OP_SERVICE_ACCOUNT_TOKEN`, `BW_SESSION`, `GNUPGHOME`). Ele tem 30 segundos, e o que escreve no stderr é descartado.
- O `keyholder_list` mostra os provedores, não as entradas: diga ao agente qual entrada usar.
- Provedores funcionam sem cofre: sem nenhum `BAO_*` definido, as referências `ext://` continuam resolvendo, e `vault://`, `bao://` e `kh://` avisam que não há sessão. O `keyholder-mcp exec` também aceita referências `ext://`.

Para colocar um prefixo na frente de toda entrada, escreva-o no comando: `["pass","show","my-project/{key}"]`.

| Cofre | O valor da variável | Referência |
| --- | --- | --- |
| [pass](https://www.passwordstore.org/) | `["pass","show","{key}"]` | `{{ext://pass/work/github#1}}` |
| gopass | `["gopass","show","-o","{key}"]` | `{{ext://gopass/work/github}}` |
| 1Password | `["op","read","op://{key}"]` | `{{ext://op/Private/github/password}}` |
| Bitwarden | `["bw","get","password","{key}"]` | `{{ext://bw/github}}` |
| Bitwarden Secrets Manager | `["bws","secret","get","{key}"]` | `{{ext://bws/<secret id>#value}}` |
| Chaves do macOS | `["security","find-generic-password","-w","-s","{key}"]` | `{{ext://keychain/github}}` |
| GNOME Keyring (Secret Service) | `["secret-tool","lookup","service","{key}"]` | `{{ext://keyring/github}}` |
| AWS Secrets Manager | `["aws","secretsmanager","get-secret-value","--secret-id","{key}","--query","SecretString","--output","text"]` | `{{ext://awssm/prod/db#password}}` |
| Google Secret Manager | `["gcloud","secrets","versions","access","latest","--secret","{key}"]` | `{{ext://gsm/api-token}}` |
| Azure Key Vault | `["az","keyvault","secret","show","--vault-name","my-vault","--name","{key}","--query","value","-o","tsv"]` | `{{ext://akv/api-token}}` |
| Doppler | `["doppler","secrets","get","{key}","--plain"]` | `{{ext://doppler/API_TOKEN}}` |
| Infisical | `["infisical","secrets","get","{key}","--plain"]` | `{{ext://infisical/API_TOKEN}}` |

O [tutorial de provedores](tutorials/providers.md) roda a linha do `pass` contra a ferramenta real. As outras linhas seguem a documentação de cada ferramenta e não foram executadas no CI deste projeto.

## Credenciais dinâmicas

Com os plugins de segredos da [AWS](https://github.com/openbao/openbao-plugins/tree/main/secrets/aws) e do [Google Cloud](https://github.com/openbao/openbao-plugins/tree/main/secrets/gcp) do OpenBao, um comando pode rodar com uma credencial de nuvem criada só para aquela execução.

| Entrada em `credentials` | Lê | Define no filho |
| --- | --- | --- |
| `aws:<caminho>`, por exemplo `aws:aws/creds/deploy` | `access_key`, `secret_key`, `session_token` | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, e `AWS_SESSION_TOKEN` quando o tipo de credencial tem um |
| `gcp:<caminho>`, por exemplo `gcp:gcp/roleset/viewer/token` | `token` | `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE` (um arquivo temporário para o gcloud) e `GOOGLE_OAUTH_ACCESS_TOKEN` |

O preset também remove as variáveis herdadas daquela nuvem (`AWS_*`; `CLOUDSDK_AUTH_*`, `GOOGLE_OAUTH_ACCESS_TOKEN`, `GOOGLE_APPLICATION_CREDENTIALS`), para a credencial nova nunca se misturar com um perfil ou token do ambiente do servidor.

Quando o comando termina, o Keyholder revoga cada lease criado pela execução. O efeito depende da credencial:

| Credencial | Depois da execução |
| --- | --- |
| AWS `iam_user` | Revogada: o OpenBao apaga o usuário IAM e a chave dele |
| AWS `assumed_role`, `federation_token`, `session_token` (STS) | Não pode ser revogada; vale até o TTL do role (o mínimo da AWS é 15 minutos) |
| Token de acesso de roleset ou conta do GCP | O plugin não cria lease; vale até expirar (até uma hora) |

Prefira roles `iam_user` quando a credencial precisa morrer junto com o comando. Um lease que não pôde ser revogado aparece em `notes`. Passo a passo: [tutorial de credenciais de nuvem](tutorials/cloud.md).

Qualquer outro engine é usado com uma referência `bao://` para o caminho dele, depois que o caminho entra em `KEYHOLDER_DYNAMIC`:

| Engine | Referência |
| --- | --- |
| TOTP: o código de uso único do momento | `{{bao://totp/code/my-app#code}}` |
| PKI: um certificado para um nome | `{{bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate}}` e `#private_key` |
| Banco de dados: um usuário criado para a execução | `{{bao://database/creds/readonly#username}}` e `#password` |
| SSH: uma chave pública assinada | `{{bao://ssh/sign/deploy?public_key=<chave>#signed_key}}` |

Os parâmetros vão depois do caminho, como numa URL: `?nome=valor&nome=valor`. Um valor pode ter letras, dígitos e `_ . @ : / , * + -` como são; qualquer outro caractere é escrito como `%XX` (`%20` para um espaço). Sem parâmetros o caminho é lido; com parâmetros o Keyholder os escreve no caminho, que é como se pede a um engine que crie um segredo. Dentro de uma execução, cada caminho com seus parâmetros é pedido uma vez, então um certificado e a chave dele combinam. `KEYHOLDER_DYNAMIC` lista o caminho, sem parâmetros; o que os parâmetros podem ser é assunto da role no cofre. O [tutorial de engines](tutorials/engines.md) roda as linhas de TOTP e PKI contra um OpenBao real, e o [tutorial de banco de dados](tutorials/database.md) roda a de banco de dados contra um PostgreSQL real; a de SSH não foi executada no CI deste projeto.

## Política

A [política de exemplo](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-project-read.hcl) concede exatamente o que as três tools precisam para um projeto:

| Caminho | Permissões | Usado por |
| --- | --- | --- |
| `secret/data/my-project/*` | read | `keyholder_run` (resolver), `keyholder_list` (nomes dos campos) |
| `secret/metadata/my-project`, `.../*` | list, read | `keyholder_list` |
| `auth/token/lookup-self` | read | `keyholder_status` (já está na política `default` do OpenBao) |
| `cubbyhole/keyholder`, `.../*` | create, update, read, list, delete | Valores entregues com [`/kh`](#kh-um-segredo-entregue-no-chat) (já está na política `default` do OpenBao) |

Para credenciais dinâmicas, acrescente uma segunda política como a [`deploy/policy-cloud.hcl`](https://github.com/Mpaape/keyholder-mcp/blob/main/deploy/policy-cloud.hcl): `read` em cada caminho de `KEYHOLDER_DYNAMIC` e `update` em `sys/leases/revoke`, que o Keyholder usa para revogar depois da execução.

Sem `lookup-self`, o `keyholder_status` estima o TTL pela resposta do desembrulho e avisa isso em `session_error`.

A política `default` do OpenBao já deixa um token usar o próprio cubbyhole. Só um token criado com `-no-default-policy` precisa dos caminhos de cubbyhole da política de exemplo; sem eles o `/kh` responde que o token da sessão não pode usar o cubbyhole.

## Trilha de auditoria

Cada `keyholder_run` escreve uma linha no stderr do servidor, que os clientes MCP guardam nos logs do servidor:

```text
2026/10/13 22:35:40 audit cmd="curl" refs=[vault://my-project/dev/API_TOKEN] exit=0 dur=8ms status=ok
```

Ela registra o nome do comando, as referências, o código de saída, a duração e o resultado. Nunca valores, nunca argumentos.

Cada valor entregue com [`/kh`](#kh-um-segredo-entregue-no-chat) também escreve uma linha, com a referência e o tempo de vida, nunca o valor:

```text
2026/10/13 22:35:12 audit stash ref=kh://k7f3a9qd ttl=1h
```

Os horários são UTC. Os [audit devices](https://openbao.org/docs/audit/) do próprio OpenBao registram cada leitura do lado do cofre.

## khcall

O `khcall` é um cliente MCP mínimo para depuração e para os tutoriais:

```bash
khcall [-server keyholder-mcp] -tools
khcall [-server keyholder-mcp] <chamada> ['<argumentos json>'] [<chamada> ...]
```

Uma chamada é o nome de uma tool, `+wait=<duração>` ou `+typed=<linha>`. Todas as chamadas rodam numa sessão (um servidor, um desembrulho). `+wait=7s` pausa entre chamadas. `+typed=<linha>` é o usuário digitando uma linha no chat: o `khcall` roda o hook de prompt (`keyholder-mcp stash --hook`) com essa linha, exatamente como o Claude Code faz, e imprime o que a tela do usuário mostraria. `+typed=/kh pw-fake-typed-in-the-chat` entrega um valor, e `kh://LAST` nos argumentos de uma chamada seguinte representa a referência com que essa linha foi guardada. Código de saída: 0 quando todas dão certo, 1 quando uma tool reporta erro, 2 em erro de uso ou de protocolo.

## `/kh`: um segredo entregue no chat

Às vezes o agente precisa de um segredo que não está no cofre: uma senha que você acabou de receber, um token de uso único. Colado na conversa, ele vai para o modelo. O `/kh` o entrega ao Keyholder, e o agente recebe uma referência.

No Claude Code, com o [hook de prompt](clients.md#kh-entregar-um-segredo-pelo-chat) instalado, digite o valor depois de `/kh`:

```text
/kh pw-fake-typed-in-the-chat
```

As aspas são opcionais: um par de `"` ou `'` em volta do valor é removido, e o valor pode ter espaços. O hook, `keyholder-mcp stash --hook`, vê a linha antes do modelo, entrega o valor ao servidor Keyholder em execução daquele projeto e **bloqueia o prompt**, então a linha nunca chega ao modelo. A sua tela mostra (a mensagem é do programa, em inglês):

```text
Keyholder kept the value in the vault as {{kh://k7f3a9qd}} (expires in 1h). It was not sent to the model. Now tell the agent what to do with it, by that reference.
```

As grafias `/keyholder:kh ...` e `/mcp__keyholder__kh ...` são seguradas do mesmo jeito. Também é segurada uma linha que era para ser `/kh`, mas foi digitada ou colada diferente: em maiúsculas (`/KH`), com `:` ou `=` no lugar do espaço (`/kh:valor`), com um caractere invisível antes da barra, com o valor na linha seguinte, ou com `/kh` no começo de uma linha posterior do prompt.

| Ponto | Comportamento |
| --- | --- |
| Onde o valor fica | No **cubbyhole** do próprio token da sessão no OpenBao, em `cubbyhole/keyholder/<id>`. O cubbyhole é um armazenamento privado de um único token: nenhum outro token, nem o root, consegue lê-lo, e o OpenBao o destrói quando o token expira ou é revogado |
| Por quanto tempo | `KEYHOLDER_TEMP_TTL`, padrão `1h`, e nunca mais que o token da sessão |
| Quantos | No máximo 50 por sessão |
| O que o agente vê | O `keyholder_list` mostra `{"ref": "kh://<id>", "expires_in_seconds": N}` em `temporary`: só nomes, nunca valores |
| Como o agente usa | `{{kh://<id>}}` no `keyholder_run`, onde `{{vault://...}}` funciona: `args`, `env` e `files`. A saída vem mascarada como `[hidden:kh://<id>]`, e a referência aparece em `refs_used` e na linha de auditoria |
| Escopo | Não passa pelo `KEYHOLDER_SCOPE`: o valor pertence à sessão, não a um caminho de projeto |
| `exec` | O `keyholder-mcp exec` recusa `kh://`: é um processo separado, outra sessão |

Passado o tempo, o `keyholder_run` responde `kh://<id>: this temporary value expired; the user must give it again with /kh`.

### `keyholder-mcp stash`

```bash
keyholder-mcp stash [--hook]
```

Sem a flag, rode num terminal, no diretório do projeto. Ele lê o valor do stdin, digitado sem eco num terminal, entrega à sessão e imprime a referência:

```text
$ keyholder-mcp stash
Value (not shown):
{{kh://k7f3a9qd}} (expires in 1h)
```

É o jeito mais seguro: o valor nunca encosta no cliente de chat. Funciona com qualquer cliente MCP. O valor nunca é lido de um argumento.

Com `--hook` ele é o hook de prompt do cliente de chat: lê o JSON do hook no stdin e responde com um bloqueio quando o prompt é uma linha `/kh`. Qualquer outro prompt passa intacto.

### Como o hook e o servidor se encontram

O servidor escuta num socket Unix, num diretório privado do seu usuário: `$XDG_RUNTIME_DIR/keyholder-mcp/`, ou `kh-<uid>` dentro do diretório temporário, com modo 0700. O nome do socket vem do diretório do projeto e do id do processo do servidor. O diretório do projeto é o `CLAUDE_PROJECT_DIR`, que o Claude Code informa tanto aos hooks quanto aos servidores MCP; sem essa variável, é o diretório em que o processo foi iniciado. O outro lado precisa ser o mesmo usuário do sistema. Se houver várias sessões do Keyholder abertas para o mesmo projeto, cada uma guarda o valor com a própria referência. Com um cliente que não define `CLAUDE_PROJECT_DIR`, rode o `keyholder-mcp stash` no diretório em que esse cliente iniciou o servidor.

### Uma linha `/kh` nunca segue adiante

O hook falha fechado. Uma vez que a linha é uma linha `/kh`, ela é sempre bloqueada, mesmo quando nenhuma sessão pôde receber o valor:

```text
Keyholder could not keep the value: no Keyholder session is open for this project; start the agent with the keyholder MCP server and a valid token first. Nothing was sent to the model.
```

Não há um prompt MCP para isso, de propósito: testado com o Claude Code 2.1, os argumentos de um prompt MCP são enviados ao modelo.

### Limites

Verificados em teste com o Claude Code 2.1.336. O [modelo de segurança](security.md#um-segredo-digitado-no-chat-kh) diz o que cada um significa.

1. **Só Linux, macOS e WSL.** O hook e o servidor conversam por um socket Unix. No Windows nativo o hook ainda bloqueia a linha e avisa; use o WSL.
2. **Só o Claude Code, para a linha `/kh`.** Ela depende de um hook de prompt capaz de bloquear. Com outros clientes, use o `keyholder-mcp stash` num terminal.
3. **A linha é digitada no cliente de chat.** O modelo não a recebe, mas o próprio cliente e outros hooks de prompt instalados na máquina recebem a mesma linha. Se houver uma ferramenta de memória ou de log com o próprio hook `UserPromptSubmit`, use o `keyholder-mcp stash` num terminal.
4. **Os mesmos limites de toda referência.** O comando executado recebe o valor, e o mascaramento cobre o valor e suas codificações comuns, não toda transformação.

Gravado no [tutorial de entrega de um segredo](tutorials/handover.md).

## `{{file:VAR}}`: um arquivo de credencial como argumento

Algumas ferramentas recebem o arquivo de credencial onde você apontar, não por variável: `ssh -i`, `curl --key`, `curl -K`, `psql` com `PGPASSFILE`. Declare o arquivo em `files` e use `{{file:VAR}}` onde a ferramenta espera o caminho, em `args` ou em `env`:

```json
{"command": "curl",
 "args": ["-sS", "-K", "{{file:CFG}}", "https://api.example.com/health"],
 "files": {"CFG": "header = \"Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}\""}}
```

O arquivo tem modo 0600, guarda o valor resolvido, existe só durante a execução e é apagado depois; a saída volta mascarada como sempre. Um `VAR` desconhecido é erro, e um arquivo não pode conter `{{file:...}}`. Gravado no [tutorial de início rápido](tutorials/quickstart.md#4-um-arquivo-de-credencial-como-argumento).

## `exec`: um serviço com os segredos no ambiente

Para um processo de longa duração no host (um servidor de API, um servidor de modelo) que precisa de uma chave, o `exec` substitui o arquivo `.env`:

```bash
keyholder-mcp exec -e UPSTREAM_BEARER='{{vault://my-project/prod/API_KEY}}' -- ./server --port 8080
```

`UPSTREAM_BEARER` é a variável que o seu serviço lê. O template é resolvido no cofre quando o processo inicia e vai só para o ambiente dele. Nada é escrito em disco, nada passa por argumento ou shell, e `BAO_*`, `VAULT_*`, `KEYHOLDER_*` nunca chegam ao filho. Sinais são encaminhados; o código de saída é o do filho; leases `bao://` são revogados quando ele termina. Valem os mesmos `BAO_ADDR`, `BAO_WRAPPING_TOKEN` (ou `BAO_TOKEN`), `KEYHOLDER_SCOPE` e `KEYHOLDER_DYNAMIC`. Uma referência `kh://` é recusada: ela pertence à sessão MCP que a recebeu, e o `exec` é outro processo, com outra sessão.

Limites, ditos claramente: o valor vive na memória do processo e pode ser lido por qualquer processo do mesmo usuário do sistema (por exemplo via `/proc`). Repassá-lo a `docker run -e` o coloca no `docker inspect`; rode o serviço nativamente, ou dê ao container o mecanismo de arquivo de token.
