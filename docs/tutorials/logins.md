# Tutorial: logins

## Goal

Many programs do not take a password as an argument: they ask for it. At the end you will have handed ssh, sudo, su and git each its credential the way it wants it, from the vault, and seen an HTTP Basic password stay hidden even in base64.

Every command and output below comes from a real run, recorded in `demo/tutorials/logins/expected/` and checked by `kh-tutorials check`. The programs are the real ones: an OpenSSH server with password and key logins, sudo and su with real accounts, and a git repository over SSH.

| The program asks | You give it in `keyholder_run` |
| --- | --- |
| through an askpass helper: ssh (password or key passphrase), `sudo -A`, git | `askpass` |
| on standard input: `sudo -S`, `su`, `docker login --password-stdin` | `stdin` |
| for a private key: ssh, scp, rsync, git over SSH | `ssh_keys` |
| on its terminal and nowhere else: ssh without a helper, `doas`, `passwd`, a database shell | `prompts` |
| in a header or an argument: curl, most API clients | a placeholder in `args` |

## Run it

The tutorial needs accounts with passwords and an SSH server, so it runs in a container: `kh-tutorials` builds the image, starts it and runs the cases inside, as an unprivileged user. You need Docker besides `cargo` and `bao`.

```bash
cargo run -p kh-tutorials -- run logins
cargo run -p kh-tutorials -- check logins
```

Source, with the image's Dockerfile: [`tools/tutorials/src/tutorials/logins.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/logins.rs). The machine has two accounts: `agent`, who runs Keyholder and may use sudo with a password, and `deploy`, reached over SSH. Every password is fake.

## 1. ssh asks for a password

ssh never reads a password from an argument or a variable. It runs the program named by `SSH_ASKPASS` and reads the answer from it. With `askpass`, Keyholder is that program for the length of the run: ssh asks, and the answer comes from the vault.

```text
--8<-- "demo/tutorials/logins/expected/01-ssh-password.txt"
```

## 2. A private key, without a file

`ssh_keys` loads the key into an ssh-agent that Keyholder starts for this run and stops after it. ssh finds the agent through `SSH_AUTH_SOCK`; the key is never written to disk. The second call shows that nothing stays behind. A key locked by a passphrase takes the passphrase from `askpass`.

```text
--8<-- "demo/tutorials/logins/expected/02-ssh-key.txt"
```

## 3. sudo

`sudo -A` asks through the askpass helper; `sudo -S` reads the password from standard input, so it goes in `stdin`, ended by a line end.

```text
--8<-- "demo/tutorials/logins/expected/03-sudo.txt"
```

## 4. su

su reads the password from standard input when it has no terminal. Its prompt, `Password: `, is in stderr; the password is not.

```text
--8<-- "demo/tutorials/logins/expected/04-su.txt"
```

## 5. git over SSH

git starts ssh, and ssh asks the same helper. Over HTTPS git asks twice, for the user and for the password: give `askpass` a list, such as `[{"prompt":"Username","answer":"ci-bot"},{"prompt":"Password","answer":"{{vault://my-project/git/TOKEN}}"}]`.

```text
--8<-- "demo/tutorials/logins/expected/05-git.txt"
```

## 6. HTTP Basic

`curl -u user:password` sends the pair in base64, and this API reflects the header back. The agent reads the label in place of the password's part of the base64: masking covers the value as it is and in base64, hexadecimal and URL encoding.

```text
--8<-- "demo/tutorials/logins/expected/06-http-basic.txt"
```

## 7. A program that asks only on its terminal

Some programs read a password from the terminal they run in and from nowhere else. With `prompts` the command gets a terminal of its own, and Keyholder types the answer when the question appears. Here ssh, with no askpass, asks on the terminal. The answer is typed only after the program has turned echo off, so it is not in the output; if a program asks with echo still on, nothing is typed and the run ends.

```text
--8<-- "demo/tutorials/logins/expected/07-terminal.txt"
```
