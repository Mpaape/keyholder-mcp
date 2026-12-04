# Seu agente de IA usa a credencial. E nunca a vê.

<p class="lede">O Keyholder MCP é um servidor <a href="https://modelcontextprotocol.io">MCP</a> sobre o <a href="https://openbao.org">OpenBao</a> ou o HashiCorp Vault, ou sobre o gerenciador de senhas que você já usa. O agente escreve uma referência; o Keyholder coloca o valor real no comando só na hora de executar e devolve a saída com o valor mascarado. O acesso acaba sozinho.</p>

<p class="actions"><a href="getting-started.md">Começar</a><a href="console.md">Console</a><a href="tutorials/index.md">Tutoriais</a><a href="https://github.com/Mpaape/keyholder-mcp/releases">Baixar</a></p>

<!-- kh:demo -->

## Por que não dar a chave ao agente

Agentes precisam de chaves de API, senhas, credenciais de nuvem e tokens para fazer trabalho real. Colada no chat, num `.env` ou num comando escrito pelo modelo, a credencial vai parar na conversa, em logs e em lugares que você vai esquecer. Os outros servidores MCP de OpenBao e Vault que encontramos têm uma tool que lê o segredo para o modelo. O Keyholder não tem nenhuma: o modelo só segura nomes.

## Uma execução, do começo ao fim

1. **Você guarda o segredo.** No OpenBao, um caminho por projeto, pela interface web do OpenBao ou pela CLI `bao`, fora do chat.
2. **Você emite uma sessão.** Um token embrulhado, de uso único, com TTL, entregue ao `keyholder-mcp` pelo ambiente dele.
3. **O agente roda um comando.** Ele envia `{{vault://…}}`. O Keyholder resolve na execução, roda um comando permitido sem shell e mascara a saída.
4. **O acesso acaba.** No fim do TTL toda chamada falha com uma mensagem clara. Você renova fora do chat; o agente não consegue.

## Todo jeito de um programa receber uma credencial

| O programa recebe | Você escreve no `keyholder_run` | Onde ver |
| --- | --- | --- |
| num argumento ou cabeçalho: curl e a maioria dos clientes de API | um placeholder em `args` | [Início rápido](tutorials/quickstart.md) |
| numa variável de ambiente: `GH_TOKEN`, `PGPASSWORD` | um placeholder em `env` | [Configuração](configuration.md#keyholder_run) |
| de um arquivo: `curl -K`, `ssh -i`, um kubeconfig | `files`, e `{{file:NOME}}` para o caminho | [Início rápido](tutorials/quickstart.md) |
| pela entrada padrão: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` | [Logins](tutorials/logins.md) |
| perguntando a um auxiliar: ssh com senha, `sudo -A`, git | `askpass` | [Logins](tutorials/logins.md) |
| como chave privada: ssh, scp, git por SSH | `ssh_keys`, um agente só para aquela execução | [Logins](tutorials/logins.md) |
| perguntando no terminal e em nenhum outro lugar | `prompts`, digitado num terminal da execução | [Logins](tutorials/logins.md) |
| numa variável ou arquivo do gh, da AWS CLI ou do gcloud | `env` ou `files`, e os comandos que a imprimem continuam mascarados | [gh, AWS CLI e gcloud](tutorials/clis.md) |
| como credencial de nuvem criada para uma execução: aws, gcloud | `credentials` | [Credenciais de nuvem](tutorials/cloud.md) |
| como código de uso único, certificado ou usuário de banco criado para a execução | `{{bao://caminho#campo}}` | [Segredos criados na hora do uso](tutorials/engines.md) |
| do seu gerenciador de senhas: pass, 1Password, Bitwarden, as chaves do sistema | `{{ext://provedor/entrada}}`, sem precisar de cofre | [Um gerenciador de senhas como cofre](tutorials/providers.md) |
| de você, digitada no chat sem o modelo ver | `/kh`, depois `{{kh://id}}` | [Entregar um segredo no chat](tutorials/handover.md) |

## O que protege, e o que não

**Protege**

- Os valores ficam fora do chat, dos resultados das tools, dos erros e dos logs, como são e também em base64, hexadecimal e codificação de URL.
- Um token de sessão vazado morre com o TTL; um token embrulhado funciona uma vez.
- Só rodam os comandos que você nomeia, e nunca por um shell.
- Referências fora do escopo do projeto são recusadas.
- Um segredo que você digita como `/kh ...` no Claude Code fica guardado no cofre e nunca é enviado ao modelo.

**Não protege**

- O comando executado recebe o valor: ele precisa dele.
- Nem toda transformação de um valor é pega: um interpretador liberado ainda contorna o mascaramento, como mostra [o tutorial de mascaramento](tutorials/masking.md).
- Uma linha `/kh` continua visível para o próprio cliente de chat e para outros hooks de prompt instalados na máquina.
- Um agente hostil rodando com o seu usuário do sistema.

A lista completa está no [modelo de segurança](security.md), e a diferença para os outros servidores MCP de cofre está em [Comparação](comparison.md).

## Comece em cinco minutos

```bash
bao server -dev -dev-root-token-id=root-dev        # em memória, para experimentar
export BAO_ADDR=http://127.0.0.1:8200 BAO_TOKEN=root-dev
bao kv put -mount=secret my-project/dev API_TOKEN=seu-token-de-api
bao policy write my-project-read deploy/policy-project-read.hcl
bao token create -policy=my-project-read -ttl=8h -explicit-max-ttl=8h -wrap-ttl=5m -field=wrapping_token
```

Depois cadastre o `keyholder-mcp` no [Claude Code, Cursor ou Codex](clients.md) com esse token embrulhado. Cada passo explicado: [Começando](getting-started.md). Cada comportamento, com saída real: [Tutoriais](tutorials/index.md). Para segredos reais, rode um [cofre persistente](server.md).

Versão <!-- kh:version -->, licença MIT, escrito em Rust. [Código, issues e releases no GitHub](https://github.com/Mpaape/keyholder-mcp).
