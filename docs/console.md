# Console

`keyholder-mcp console` opens a page in your browser for what you would otherwise do with the `bao` command line: sign in to the vault, keep values in the project, give the agent a session, and hand a value to an agent that is running. It is for you, the person at the vault; the agent never uses it.

```bash
keyholder-mcp console
```

It prints an address and opens it in your browser:

```text
Keyholder console: http://127.0.0.1:<port>/?k=<key>
Open it in your browser. Ctrl-C stops the console and signs you out.
```

The defaults of the sign-in form come from the same variables as the server: `BAO_ADDR`, `KEYHOLDER_SCOPE`, `KEYHOLDER_KV_MOUNT`, `KEYHOLDER_ALLOW`, and `BAO_CACERT` and the other TLS settings for the connection. `--port N` picks the port (any free one by default) and `--no-browser` only prints the address. The pages are in English and Brazilian Portuguese, following the browser, with a link to switch.

The [console tutorial](tutorials/console.md) runs every step below against a real OpenBao.

## Sign in

| Method | You type | In the vault |
| --- | --- | --- |
| Token | a token | any token, for example the dev server's `root-dev` |
| User and password | user and password | the `userpass` method |
| LDAP | user and password | the `ldap` method |
| AppRole | role id and secret id | the `approle` method |

Each method has a **login path** field for a method enabled somewhere other than its default path. For signing in through a browser (OIDC) or any other method, use the vault's own web UI, at `/ui/` of its address, and sign in to the console with a token from there.

The account needs to write the project's secrets, write a policy and create tokens without a parent (`create-orphan`), so the agent's session outlives the console's sign-in. A policy for that, with `my-project` as the project:

```hcl
path "secret/data/my-project/*" { capabilities = ["create", "read", "update", "delete"] }
path "secret/metadata/my-project" { capabilities = ["list"] }
path "secret/metadata/my-project/*" { capabilities = ["list", "read", "delete"] }
path "sys/policies/acl/my-project-read" { capabilities = ["create", "update", "read"] }
path "auth/token/create-orphan" { capabilities = ["create", "update", "sudo"] }
```

The token stays in the console's memory. A token the console got by logging in is revoked when you sign out or stop the console; a token you typed is yours, and the console leaves it as it was.

## Keep values

The page lists the project's secrets by reference, `{{vault://my-project/dev/API_TOKEN}}`, never by value. To keep one, give where inside the project (`dev`, `prod/db`), a name and the value. The value goes to the vault and is not shown again; a value with the same name is replaced, and the other names of that secret are kept. **Remove** deletes one name, and the secret with it when it was the last.

## Issue a session

**Issue the session** does in one step what [Getting started](getting-started.md) does with `bao`:

1. it writes a policy that reads and lists this project only (by default `<project>-read`);
2. it creates a token with that policy, and any others you list, lasting the time you choose (`8h` by default);
3. it shows the token **wrapped**, once: it works one time, within 15 minutes.

The token is an orphan: signing out of the console, stopping it or the end of your own login does not end the agent's session; only its own time does, or revoking it in the vault.

Below the token the page has the configuration for Claude Code, Cursor and Codex, with your vault address, project and allowed commands filled in. The configuration reads the token from the environment, so no file holds it: put the `export` line in the terminal that starts your client, then start it. To renew access later, issue a new session and restart the client.

## Hand a value to a running agent

The same as typing `/kh <value>` in Claude Code, for any client: the value goes to the Keyholder server of the project directory you give, which keeps it in its session and returns a `{{kh://id}}` reference to tell the agent. Linux, macOS and WSL, like `/kh`; how the value is kept and when it expires: [Configuration](configuration.md#kh-a-secret-handed-over-in-the-chat).

## How it keeps to your browser

The console is a local page that writes to your vault, so it only answers your browser:

- it listens on `127.0.0.1` only;
- the key in the printed address is exchanged for a cookie (`HttpOnly`, `SameSite=Strict`) of this run; another browser or a page without it gets HTTP 403;
- a request that names another host is refused, so a site that resolves its own name to `127.0.0.1` cannot reach it;
- every form carries a token of this run, and a form posted from another origin is refused;
- every answer is `Cache-Control: no-store`, with a `Content-Security-Policy` that loads nothing from elsewhere and forbids framing.

No page carries a value back: the tutorial searches every page the console served for the passwords, secret ids and values typed into it, and finds none. The only secret a page shows is the wrapped token of a session you just issued, once.

The pages are plain HTML forms, with no script: every field has a label and a description tied to it, messages are announced to screen readers, and everything works from the keyboard.
