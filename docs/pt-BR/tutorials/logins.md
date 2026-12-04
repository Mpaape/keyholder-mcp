# Tutorial: logins

## Objetivo

Muitos programas não aceitam a senha como argumento: eles perguntam. Ao final você terá entregado ao ssh, ao sudo, ao su e ao git a credencial de cada um do jeito que ele pede, a partir do cofre, e visto uma senha de HTTP Basic continuar escondida até em base64.

Cada comando e cada saída abaixo vêm de uma execução real, gravada em `demo/tutorials/logins/expected/` e conferida por `kh-tutorials check`. As saídas são do programa, em inglês. Os programas são os de verdade: um servidor OpenSSH com login por senha e por chave, sudo e su com contas reais e um repositório git por SSH.

| O programa pede | Você entrega no `keyholder_run` |
| --- | --- |
| por um auxiliar askpass: ssh (senha ou frase da chave), `sudo -A`, git | `askpass` |
| na entrada padrão: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` |
| uma chave privada: ssh, scp, rsync, git por SSH | `ssh_keys` |
| no terminal e em nenhum outro lugar: ssh sem auxiliar, `doas`, `passwd`, um shell de banco de dados | `prompts` |
| num cabeçalho ou argumento: curl e a maioria dos clientes de API | um placeholder em `args` |

## Como rodar

O tutorial precisa de contas com senha e de um servidor SSH, então roda num contêiner: o `kh-tutorials` constrói a imagem, sobe o contêiner e executa os casos lá dentro, como usuário sem privilégio. Você precisa do Docker, além de `cargo` e `bao`.

```bash
cargo run -p kh-tutorials -- run logins
cargo run -p kh-tutorials -- check logins
```

Fonte, com o Dockerfile da imagem: [`tools/tutorials/src/tutorials/logins.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/logins.rs). A máquina tem duas contas: `agent`, que roda o Keyholder e pode usar sudo com senha, e `deploy`, acessada por SSH. Todas as senhas são falsas.

## 1. O ssh pede uma senha

O ssh nunca lê a senha de um argumento nem de uma variável. Ele executa o programa indicado em `SSH_ASKPASS` e lê a resposta dele. Com `askpass`, o Keyholder é esse programa enquanto a execução durar: o ssh pergunta, e a resposta vem do cofre.

```text
--8<-- "demo/tutorials/logins/expected/01-ssh-password.txt"
```

## 2. Uma chave privada, sem arquivo

`ssh_keys` carrega a chave num ssh-agent que o Keyholder inicia para esta execução e encerra ao final. O ssh encontra o agente por `SSH_AUTH_SOCK`; a chave nunca é gravada em disco. A segunda chamada mostra que nada fica para trás. Uma chave protegida por frase recebe a frase pelo `askpass`.

```text
--8<-- "demo/tutorials/logins/expected/02-ssh-key.txt"
```

## 3. sudo

`sudo -A` pergunta pelo auxiliar askpass; `sudo -S` lê a senha da entrada padrão, então ela vai em `stdin`, terminada por uma quebra de linha.

```text
--8<-- "demo/tutorials/logins/expected/03-sudo.txt"
```

## 4. su

O su lê a senha da entrada padrão quando não tem terminal. O aviso dele, `Password: `, aparece no stderr; a senha não.

```text
--8<-- "demo/tutorials/logins/expected/04-su.txt"
```

## 5. git por SSH

O git inicia o ssh, e o ssh pergunta ao mesmo auxiliar. Por HTTPS o git pergunta duas vezes, o usuário e a senha: passe uma lista em `askpass`, como `[{"prompt":"Username","answer":"ci-bot"},{"prompt":"Password","answer":"{{vault://my-project/git/TOKEN}}"}]`.

```text
--8<-- "demo/tutorials/logins/expected/05-git.txt"
```

## 6. HTTP Basic

`curl -u usuário:senha` envia o par em base64, e esta API devolve o cabeçalho. O agente lê o rótulo no lugar da parte do base64 que era a senha: o mascaramento cobre o valor como ele é e também em base64, hexadecimal e codificação de URL.

```text
--8<-- "demo/tutorials/logins/expected/06-http-basic.txt"
```

## 7. Um programa que só pergunta no terminal

Alguns programas leem a senha do terminal em que rodam e de nenhum outro lugar. Com `prompts` o comando ganha um terminal próprio, e o Keyholder digita a resposta quando a pergunta aparece. Aqui o ssh, sem askpass, pergunta no terminal. A resposta só é digitada depois que o programa desliga o eco, então ela não aparece na saída; se um programa perguntar com o eco ligado, nada é digitado e a execução termina.

```text
--8<-- "demo/tutorials/logins/expected/07-terminal.txt"
```
