# Tutoriais

Todo tutorial é **executável**. Cada um é um módulo Rust em `tools/tutorials/src/tutorials/`, executado pelo `kh-tutorials`: cada caso grava a saída real da última execução em `demo/tutorials/<tutorial>/out/`, e `kh-tutorials check` compara `out/` com `expected/`. As saídas destas páginas são incluídas direto de `expected/` na hora do build do site, então não ficam desatualizadas. O CI roda todos os tutoriais e a conferência a cada mudança.

Valores que mudam entre execuções aparecem pela forma: `<timestamp>`, `<duration>`, `<ttl>`, `<time>`, `<id>`, `<seconds>`, e `<wrapped token>` para o token, que nunca é impresso.

| Tutorial | Casos |
| --- | --- |
| [Um cofre pessoal num comando](personal.md) | 1. o `setup` cria o cofre; 2. o `set` guarda duas API keys, o `ls` as lista; 3. o agente usa uma sem configuração de cofre, mascarada; 4. depois de reiniciar o cofre sobe e se destranca sozinho |
| [Início rápido](quickstart.md) | 1. o humano guarda um segredo e uma política; 2. o agente vê as tools, a sessão e os nomes; 3. o agente chama uma API com o token, mascarado; 4. um arquivo de credencial como argumento, via `{{file:VAR}}` |
| [O console](console.md) | 1. entrar com usuário e senha, uma senha errada recusada; 2. guardar e remover valores, listados pela referência; 3. emitir uma sessão, sair, e um agente depois usa a sessão; 4. entrar com AppRole e com token, e nenhuma página mostra um valor |
| [Acesso temporário](access.md) | 1. um token embrulhado abre uma sessão, reusar falha; 2. um token de 5 segundos expira no meio da sessão; 3. sem token o servidor explica e recusa; 4. a expiração revoga os leases que o token criou |
| [Proteções](guardrails.md) | 1. só o escopo do projeto, mesmo com política ampla; 2. comando fora da lista, com caminho ou com placeholder; 3. variáveis reservadas; 4. o token do cofre nunca chega ao processo filho |
| [Mascaramento e seu limite](masking.md) | 1. um valor refletido é mascarado; 2. o valor em base64 também é mascarado; 3. LIMITE: um interpretador liberado transforma o valor e escapa do mascaramento |
| [Logins](logins.md) | 1. o ssh pede uma senha, respondida pelo askpass; 2. uma chave privada num ssh-agent que dura uma execução; 3. sudo, por askpass e pela entrada padrão; 4. su; 5. git por SSH; 6. HTTP Basic, mascarado em base64; 7. um programa que só pergunta no terminal |
| [Entregar um segredo no chat](handover.md) | 1. o usuário digita `/kh <valor>`, o agente lista e usa por referência; 2. o valor expira depois de `KEYHOLDER_TEMP_TTL`; 3. outra sessão não consegue listar nem usar; 4. outras linhas passam intactas, e uma linha `/kh` é barrada mesmo quando não pode ser guardada |
| [Um gerenciador de senhas como cofre](providers.md) | 1. uma entrada do `pass` usada pelo nome, sem cofre; 2. um campo de uma entrada em JSON; 3. uma entrada ou um provedor que não existe |
| [Login no cofre](vault-logins.md) | 1. uma sessão aberta por AppRole; 2. AppRole com o secret id embrulhado, de uso único; 3. um usuário e uma senha, e a senha errada recusada |
| [Segredos criados na hora do uso](engines.md) | 1. um código de uso único (TOTP) usado por referência; 2. um certificado emitido para o nome que o agente pede, com o lease revogado depois da execução |
| [Senhas de banco de dados](database.md) | Contra um PostgreSQL de verdade: 1. psql com uma senha guardada; 2. um usuário de banco criado para uma execução e apagado depois dela |
| [O HashiCorp Vault como cofre](hashicorp-vault.md) | Contra um HashiCorp Vault de verdade: 1. um segredo guardado; 2. um valor entregue com `/kh`; 3. um certificado criado para uma execução |
| [gh, AWS CLI e gcloud](clis.md) | 1–3. cada ferramenta com uma credencial do cofre, e os comandos que a imprimem, mascarados; 4. variáveis herdadas não repassadas, os logins da própria máquina como limite, e como afastá-los; 5. um valor que um comando salvou continua mascarado depois |
| [Credenciais de nuvem](cloud.md) | 1. o humano habilita o engine da AWS; 2. o agente vê o caminho dinâmico; 3. a AWS CLI roda com uma credencial criada para a execução e revogada depois; 4. caminhos fora da lista são recusados; 5. o gcloud recebe o token por um arquivo temporário |
| [Cofre persistente](server.md) | 1. inicializar uma vez, destrancar com 2 de 3 chaves; 2. configurar e revogar o token root; 3. Keyholder por TLS, e recusado sem a CA; 4. um reinício tranca o cofre, o token embrulhado sobrevive; 5. backup por snapshot |

## Como rodar

Precisa de `cargo`, `bao` (CLI do OpenBao) e `curl`. O tutorial de engines também precisa de `openssl`. O tutorial de mascaramento também precisa de `python3`, o interpretador que ele libera de propósito para mostrar o limite; os de logins, de provedores, de banco de dados, das ferramentas de linha de comando e do HashiCorp Vault precisam do Docker (um contêiner com contas e servidor SSH; um com um repositório de senhas; um com PostgreSQL; um com gh, AWS CLI e gcloud; a imagem oficial do Vault); e o de nuvem precisa de `aws`, `gcloud`, [moto](https://github.com/getmoto/moto) e do plugin de AWS do OpenBao (veja a página dele). A API local que os tutoriais chamam e os certificados do tutorial do cofre persistente são feitos pelo próprio `kh-tutorials`. Nada toca um cofre real: cada execução sobe o próprio OpenBao em `127.0.0.1:18200` (um servidor de desenvolvimento em memória ou, no cofre persistente, um servidor com os dados num diretório temporário), com segredos falsos, e o derruba ao final.

```bash
cargo run -p kh-tutorials -- list                      # os tutoriais
cargo run -p kh-tutorials -- run quickstart            # todos os casos; grava out/
cargo run -p kh-tutorials -- check quickstart          # compara out/ com expected/
cargo run -p kh-tutorials -- run quickstart 03-run     # um caso só
cargo run -p kh-tutorials -- test all                  # roda e confere todos os tutoriais
```

`KH_BIN_DIR=<dir>` usa `keyholder-mcp` e `khcall` já compilados em vez de compilar.
