# Security policy

Keyholder MCP handles credentials. If you found a way for an agent to see a secret value, the vault token, the wrapped token or a value typed as `/kh ...`, or to run something outside the command allow list or the project scope, **do not open a public issue**.

Report it through [GitHub private vulnerability reporting](https://github.com/Mpaape/keyholder-mcp/security/advisories/new), with steps to reproduce. Use fake secrets in the report.

## Supported versions

The project is a proof of concept. Fixes go to `main`; there are no maintained release branches yet.

## Known limits (not vulnerabilities)

- The executed command receives the secret value, as any real use of a credential does.
- Masking covers the value and its common encodings (base64, hexadecimal, URL); a command that transforms the secret some other way exposes it. That is why shells and interpreters (`sh`, `bash`, `python`, `env`) must never be in `KEYHOLDER_ALLOW`.
- A `/kh` line is typed into the chat client. The model does not receive it, but the client itself and other prompt hooks installed on the machine do, and a blocked prompt can remain in the client's local files. `keyholder-mcp stash` in a terminal keeps the value out of the chat client. `/kh` works on Linux, macOS and WSL only.
- There is no protection against a hostile agent running as the same OS user.

Details: [Security model](https://mpaape.github.io/keyholder-mcp/security/).

---

## Português

Se você encontrou uma forma de um agente ver um valor de segredo, o token do cofre, o token embrulhado ou um valor digitado como `/kh ...`, ou rodar algo fora da lista de comandos ou do escopo do projeto, **não abra uma issue pública**. Reporte pelo [aviso privado de vulnerabilidade do GitHub](https://github.com/Mpaape/keyholder-mcp/security/advisories/new), com os passos para reproduzir e segredos falsos.

Limites conhecidos, que não são vulnerabilidades: o comando executado recebe o valor; o mascaramento cobre o valor e suas codificações comuns, não toda transformação; uma linha `/kh` é digitada no cliente de chat, então o modelo não a recebe, mas o próprio cliente e outros hooks de prompt instalados na máquina sim, e um prompt bloqueado pode ficar em arquivos locais do cliente (o `keyholder-mcp stash` num terminal deixa o valor fora do cliente de chat; o `/kh` só funciona em Linux, macOS e WSL); não há proteção contra um agente hostil com o mesmo usuário do sistema. Detalhes no [Modelo de segurança](https://mpaape.github.io/keyholder-mcp/pt-BR/security/).
