# Modelo de segurança

O Keyholder reduz o alcance de um vazamento de credencial: os valores ficam fora da conversa, o acesso expira, e só comandos nomeados num projeto conseguem usá-los. Ele **não** impede um agente hostil que já roda com o seu usuário do sistema. Esta página diz exatamente onde está essa linha.

## O que é protegido

| Ameaça | Mitigação | Onde é demonstrado |
| --- | --- | --- |
| O valor aparece no chat, na descrição de uma tool ou num resultado | As tools devolvem só nomes e estado; a saída é mascarada | [Início rápido](tutorials/quickstart.md) |
| O valor vai para logs ou erros | A linha de auditoria traz comando, referências e código de saída; erros do cofre viram só um código de status | [Configuração](configuration.md#trilha-de-auditoria) |
| Uma credencial permanente vaza | Token de sessão com TTL e máximo rígido (`-explicit-max-ttl`) | [Acesso temporário](tutorials/access.md) |
| O token é interceptado a caminho do servidor | Response wrapping: uso único, TTL curto; um desembrulho que falha revela a interceptação | [Acesso temporário](tutorials/access.md) |
| O agente alcança segredos de outro projeto | `KEYHOLDER_SCOPE` checado antes de qualquer leitura, mesmo com política ampla no cofre | [Proteções](tutorials/guardrails.md) |
| O agente roda código arbitrário com o segredo | Lista de comandos pelo nome exato; sem shell; sem caminho | [Proteções](tutorials/guardrails.md) |
| Caracteres especiais de um segredo viram código | Os argumentos vão para o `exec` como lista | [Configuração](configuration.md#keyholder_run) |
| Um comando imprime uma credencial que o servidor herdou (`gh auth token` com `GH_TOKEN` no ambiente do servidor) | As variáveis de credencial do gh, da AWS CLI e do gcloud não são repassadas; uma execução só as recebe do próprio pedido | [Ferramentas de linha de comando](tutorials/clis.md) |
| Um comando salva um valor do cofre e uma execução posterior o imprime | Todo valor que as execuções resolveram continua mascarado na sessão, e os valores guardados do projeto são lidos quando ela começa | [Ferramentas de linha de comando](tutorials/clis.md) |
| O processo filho lê o token do cofre | `BAO_*`, `VAULT_*`, `KEYHOLDER_*` removidos do ambiente dele | [Proteções](tutorials/guardrails.md) |
| O agente redireciona o filho para outro cofre | Nomes de variáveis reservados são recusados em `env` | [Proteções](tutorials/guardrails.md) |
| Um comando que não termina | Timeout e teto de 64 KiB de saída | [Configuração](configuration.md#keyholder_run) |
| Uma chave de nuvem sobrevive à tarefa | Credenciais dinâmicas lidas na execução e revogadas quando o comando termina (usuários IAM da AWS são apagados) | [Credenciais de nuvem](tutorials/cloud.md) |
| O agente escolhe qualquer caminho de engine | Caminhos dinâmicos precisam estar em `KEYHOLDER_DYNAMIC`, conferidos antes da leitura | [Credenciais de nuvem](tutorials/cloud.md) |
| Um segredo que não está no cofre é colado no chat | `/kh`: um hook de prompt guarda o valor no cofre e bloqueia a linha antes de o modelo recebê-la | [Entregar um segredo no chat](tutorials/handover.md) |
| Outra sessão ou outro token lê um valor entregue com `/kh` | O valor fica no cubbyhole do próprio token da sessão, que nenhum outro token lê; ele expira e morre com o token | [Entregar um segredo no chat](tutorials/handover.md) |

## Em relação a outros servidores MCP

Os outros servidores MCP de OpenBao e Vault que encontramos expõem uma tool que lê um segredo para o modelo; o Keyholder não tem nenhuma. Veja a [Comparação](comparison.md).

## Limites conhecidos

Não são bugs; são a borda do que este desenho consegue fazer.

- **O comando executado recebe o valor.** Qualquer uso real de credencial recebe. A garantia é sobre a conversa com o modelo, não sobre o processo que usa o segredo.
- **O mascaramento cobre as formas que conhece.** O valor como ele é e também em base64, hexadecimal, codificação de URL e como texto JSON. Um interpretador liberado consegue transformá-lo de outro jeito e escapar; o [tutorial de mascaramento](tutorials/masking.md) demonstra. Mantenha shells e interpretadores fora de `KEYHOLDER_ALLOW`.
- **Um login que a pessoa fez na máquina não é mascarado.** gh, AWS CLI e gcloud encontram os próprios logins guardados (`gh auth login`, `~/.aws/credentials`, `gcloud auth login`), e o Keyholder não conhece esses valores. Dê ao servidor diretórios de configuração próprios: [Os logins da própria máquina](configuration.md#os-logins-da-propria-maquina).
- **O arquivo de chave do cofre pessoal o abre.** O `keyholder.json`, escrito pelo `keyholder-mcp setup` com modo 0600, guarda a chave de desbloqueio e um token que administra o projeto `me`. Quem usa o seu usuário na máquina consegue lê-lo, como lê o `~/.ssh`; um comando que o imprime deixa as chaves ao alcance. Ele nunca é passado a um comando, e o token do próprio agente só lê.
- **Um agente hostil com o seu usuário do sistema consegue contornar a fronteira.** Ele poderia ler a memória do servidor ou iniciar processos fora do MCP. O Keyholder não roda com um usuário separado.
- **Segredos do KV não têm lease.** Um segredo estático vale até você rotacioná-lo; só o token da sessão expira. Use [credenciais dinâmicas](configuration.md#credenciais-dinamicas) onde a nuvem permitir.
- **Nem toda credencial dinâmica pode ser revogada.** Credenciais STS da AWS e tokens de acesso do GCP só expiram (no mínimo 15 minutos no STS, até uma hora nos tokens do GCP). Prefira roles `iam_user` da AWS quando a chave precisa morrer junto com o comando.
- **Uma linha `/kh` é digitada no cliente de chat.** O modelo não a recebe, mas o cliente e outros hooks de prompt da máquina sim; e o `/kh` funciona em Linux, macOS e WSL, no Claude Code. A [próxima seção](#um-segredo-digitado-no-chat-kh) traz todos os limites.

## Um segredo digitado no chat (`/kh`)

`/kh <valor>` entrega ao agente um segredo que não está no cofre, sem colá-lo na conversa. Como funciona: [Configuração](configuration.md#kh-um-segredo-entregue-no-chat).

O que protege:

- **O modelo não recebe a linha.** Um hook de prompt a vê primeiro e bloqueia o prompt. Um prompt bloqueado não gasta nenhum turno do modelo.
- **O hook falha fechado.** Uma vez que a linha é uma linha `/kh`, ela é sempre bloqueada, mesmo quando nenhuma sessão pôde receber o valor.
- **O valor é privado à sessão.** Ele fica no cubbyhole do próprio token da sessão no OpenBao: nenhum outro token, nem o root, consegue lê-lo, e o OpenBao o destrói quando o token expira ou é revogado. Ele também expira depois de `KEYHOLDER_TEMP_TTL`.
- **A referência, nunca o valor.** A resposta do hook, o `keyholder_list`, a linha de auditoria e todo erro trazem só `kh://<id>`. A saída é mascarada como em qualquer referência.
- **A entrada é local e privada.** O valor vai do hook ao servidor por um socket Unix num diretório em que só o seu usuário entra (modo 0700), e o outro lado precisa ser o mesmo usuário do sistema.

Os limites, verificados em teste com o Claude Code 2.1.336:

1. **Só Linux, macOS e WSL.** O hook e o servidor conversam por um socket Unix. No Windows nativo o hook ainda bloqueia a linha e avisa; use o WSL.
2. **Só o Claude Code, para a linha `/kh`.** Ela depende de um hook de prompt capaz de bloquear. Com outros clientes, use o `keyholder-mcp stash` num terminal.
3. **A linha é digitada no cliente de chat.** O modelo não a recebe, mas o próprio cliente e **outros hooks de prompt instalados na máquina recebem a mesma linha**. Uma ferramenta de memória ou de log com o próprio hook `UserPromptSubmit` vai registrar o valor e pode devolvê-lo ao modelo mais tarde. A documentação do Claude Code também diz que um prompt bloqueado pode ficar em arquivos locais, como o histórico de prompts. Se houver ferramentas assim instaladas, use o `keyholder-mcp stash` num terminal.
4. **Os mesmos limites de toda referência.** O comando executado recebe o valor, e o mascaramento cobre o valor e suas codificações comuns, não toda transformação.

O `keyholder-mcp stash`, rodado num terminal no diretório do projeto, é o jeito mais seguro: ele lê o valor sem eco e o valor nunca encosta no cliente de chat.

Não há um prompt MCP para isso, de propósito: testado com o Claude Code 2.1, os argumentos de um prompt MCP são enviados ao modelo.

## Modos de execução

| Modo | O que é | Garantia |
| --- | --- | --- |
| **A. Runner** (este projeto) | O agente envia um comando com referências; o Keyholder resolve e executa | O valor nunca passa pela conversa |
| B. Ferramentas nativas | AWS CLI, gcloud ou ssh-agent leem credenciais pelos próprios mecanismos | O valor pode ficar no processo da ferramenta e em saída de depuração; não se promete isolamento absoluto |
| C. Navegador | Um componente local preenche um campo de formulário | Depende de o agente conseguir ler a página depois; fora do escopo |

Uma integração sem late binding seguro precisa dizer isso, em vez de fingir que a credencial nunca chegou ao processo.

## Segundo fator

O [Login MFA](https://openbao.org/docs/auth/login-mfa/) do OpenBao suporta TOTP (embutido, gratuito), além de Duo, Okta e PingID (serviços de terceiros). Exija-o no login que você usa para emitir os tokens embrulhados. A documentação do OpenBao avisa que o MFA embutido não impede força bruta no TOTP por padrão e recomenda limites de taxa por cliente em `/sys/mfa/validate`; por padrão ele aceita 5 falhas seguidas de TOTP. Use o OpenBao 2.3.2 ou superior: versões anteriores aceitavam códigos TOTP com espaços (CVE-2025-55003, segundo fontes secundárias).

## Reportar uma vulnerabilidade

Veja o [SECURITY.md](https://github.com/Mpaape/keyholder-mcp/blob/main/SECURITY.md): use o aviso privado de vulnerabilidade do GitHub, não uma issue pública.
