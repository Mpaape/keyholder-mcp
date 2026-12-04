# Tutorial: gh, the AWS CLI and gcloud

## Goal

At the end the agent will have called GitHub, AWS and Google Cloud through their own command-line tools with credentials from the vault, and run the commands that print a credential, seeing a label each time. You will also see the two ways a credential can reach a command without a reference, and what Keyholder does about each.

Every command and output below comes from a real run, recorded in `demo/tutorials/clis/expected/` and checked by `kh-tutorials check`. It runs in a container with gh 2.106.1, the AWS CLI 2.43.3 and gcloud 594.0.1, installed from their publishers. The services are local fakes: moto for AWS, and the tutorial's echo server, over TLS, for the GitHub and Google APIs. Every value is fake.

## Run it

```bash
cargo run -p kh-tutorials -- run clis      # needs Docker
cargo run -p kh-tutorials -- check clis
```

Source, with the image's Dockerfile: [`tools/tutorials/src/tutorials/clis.rs`](https://github.com/Mpaape/keyholder-mcp/blob/main/tools/tutorials/src/tutorials/clis.rs).

## What to write for each tool

| Tool | Takes the credential | You write in `keyholder_run` | Commands that print it, masked here |
| --- | --- | --- | --- |
| gh | `GH_TOKEN` (github.com) or `GH_ENTERPRISE_TOKEN` (GitHub Enterprise) | `"env":{"GH_TOKEN":"{{vault://my-project/github/TOKEN}}"}` | `gh auth token`, `gh auth status --show-token` |
| AWS CLI | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | `"env":{...}` with both, or `"credentials":["aws:aws/creds/<role>"]` for keys made for the run ([Cloud credentials](cloud.md)) | `aws configure export-credentials` |
| gcloud | a token file in `CLOUDSDK_AUTH_ACCESS_TOKEN_FILE` | `"files":{"CLOUDSDK_AUTH_ACCESS_TOKEN_FILE":"{{vault://my-project/gcp/ACCESS_TOKEN}}"}`, or `"credentials":["gcp:<path>"]` | `gcloud auth print-access-token` |

`aws configure list` shows the last four characters of each key, as the AWS CLI always does.

## 1. gh

gh calls the API with the token; the API's answer and the commands that print the token show a label.

```text
--8<-- "demo/tutorials/clis/expected/01-gh.txt"
```

## 2. The AWS CLI

```text
--8<-- "demo/tutorials/clis/expected/02-aws.txt"
```

## 3. gcloud

```text
--8<-- "demo/tutorials/clis/expected/03-gcloud.txt"
```

## 4. Credentials that reach a command without a reference

Three situations, in order:

1. The server's own environment has a token, as a client configuration can give it. Keyholder does not pass the credential variables of these tools on, so the command finds none ([which variables](../configuration.md#credential-variables-the-server-inherited)).
2. **The limit:** the person logged in to gh and the AWS CLI on the machine, outside Keyholder. Those values are not in the vault, Keyholder does not know them, and the commands print them.
3. The fix for that: the server gets configuration directories of its own, and the commands no longer see the machine's logins ([how](../configuration.md#the-machines-own-logins)).

```text
--8<-- "demo/tutorials/clis/expected/04-inherited.txt"
```

## 5. A value a command saved

`gh auth login` and `aws configure set` keep the value from the vault on disk, and a later run reads it back without naming the reference. It still shows a label: Keyholder remembers every value its runs resolved, and reads the project's stored values when a session starts, so this holds after a restart too.

```text
--8<-- "demo/tutorials/clis/expected/05-saved.txt"
```
