# Code review

[AurumCode](https://github.com/Mpaape/AurumCode) v2.1.0 is a stage of the CI pipeline: on every pull request, after the tests and tutorials pass, it checks the change against the project's own rules. Its verdict is the `aurumcode/policy-gate` status, which fails on an `error` finding and is required to merge into `main`. It posts its report as a pull request comment and never approves a pull request; merging is a person's decision.

## How it is wired

| File | Role |
| --- | --- |
| `.github/workflows/ci.yml`, job `aurumcode` | Calls the reusable workflow `Mpaape/AurumCode/.github/workflows/review.yml@v2.1.0` after `test` and `tutorials` |
| `.aurumcode/config.yml` | Language, publication, gate, scanners, deliberation and exceptions |
| `.aurumcode/prompt.md` | Project context sent to the model |
| `.aurumcode/skills/<name>/SKILL.md` | Project rules; each `## ` section becomes a citable rule |

Configuration and skills are read from the PR's **base branch**: a new rule applies to pull requests into `dev` once it is on `dev`, and to `dev` → `main` once it is on `main`.

| Job | Does |
| --- | --- |
| `aurumcode` | Model review, deterministic security pass, gitleaks and Semgrep; runs only when `test` and `tutorials` passed |
| `upload-sarif` | Sends the SARIF to the Security tab (code scanning); skipped on fork PRs |
| `provider` | Fails closed: without `LLM_API_KEY` and `LLM_BASE_URL`, marks `aurumcode/policy-gate` as failed |

## Secrets and variables

The same names as the AurumCode repository. Settings → Secrets and variables → Actions.

| Kind | Name | Required | Value with the Anthropic API |
| --- | --- | --- | --- |
| Secret | `LLM_API_KEY` | Yes | Your Claude API key |
| Secret | `LLM_BASE_URL` | Yes | `https://api.anthropic.com/v1` |
| Variable | `LLM_PROVIDER` | No | `anthropic` |
| Variable | `LLM_MODEL` | Depends on the provider | Model id, for example `claude-haiku-5-5` |
| Secret | `LLM_FALLBACK_1_API_KEY`, `LLM_FALLBACK_1_BASE_URL` | No | Fallback provider |
| Variable | `LLM_FALLBACK_1_PROVIDER`, `LLM_FALLBACK_1_MODEL` | No | Fallback provider |

With the [GitHub CLI](https://cli.github.com/); `gh secret set` without `--body` prompts for the value without echoing it:

```bash
gh secret set LLM_API_KEY -R Mpaape/keyholder-mcp
gh secret set LLM_BASE_URL -R Mpaape/keyholder-mcp --body "https://api.anthropic.com/v1"
gh variable set LLM_PROVIDER -R Mpaape/keyholder-mcp --body "anthropic"
gh variable set LLM_MODEL -R Mpaape/keyholder-mcp --body "claude-haiku-5-5"
```

Provider profiles and URLs: [AurumCode providers](https://github.com/Mpaape/AurumCode/blob/v2.1.0/docs/provedores.md). Dependabot PRs only get *Dependabot secrets*; to review them, add `LLM_API_KEY` and `LLM_BASE_URL` there too.

## Gate

| Setting | Effect |
| --- | --- |
| `gate.fail_on: [error]` | An `error` finding from the model, a skill or a scanner fails the check |
| `gate.inconclusive: block` | A review that did not finish (provider down, scanner failed) never passes |
| `gitleaks`, `required: true` | Secrets in any commit of the PR, not only in the final tree |
| `semgrep` | SAST; fails only on lines the PR added |

AurumCode has no linter engine for Rust. Clippy runs in the `test` job instead, with warnings as errors, before the gate.

`aurumcode/policy-gate` is a required check in the `main` ruleset ([`.github/rulesets/main.json`](https://github.com/Mpaape/keyholder-mcp/blob/main/.github/rulesets/main.json)).

## Project rules

Citable id: `<skill>#<slug of the heading>`, for example `security#sec-001`. Headings carry only the id and the title opens the body, a layout kept from AurumCode v2.0.0, whose fixed 512-token rule catalog budget is gone in v2.1.0. Rules marked "Yes" have `severity: error` and block the merge; the others are warnings.

### `security` — paths ["**"]

| Rule | Blocks |
| --- | --- |
| SEC-001 A secret value never goes back to the agent | Yes |
| SEC-002 A secret never goes to a log, an error or a file | Yes |
| SEC-003 Execution without a shell | Yes |
| SEC-004 Command allow list | Yes |
| SEC-005 The vault token stays out of the child process | Yes |
| SEC-006 Project scope | Yes |
| SEC-007 Reference validation | Yes |
| SEC-008 Masking covers all output | Yes |
| SEC-009 Token in memory only | Yes |
| SEC-010 TLS and vault address | Yes |
| SEC-011 Bounded output and time | No |
| SEC-012 New dependencies are justified | No |
| SEC-013 Public repository: nothing internal | Yes |
| SEC-014 Examples and tests use fake values only | Yes |
| SEC-015 A value typed in the chat never reaches the model | Yes |

### `review` — paths ["src/**", "tests/**", "tools/**"]

| Rule | Blocks |
| --- | --- |
| REV-001 Errors are handled and carry context | Yes |
| REV-002 New behavior comes with a test | Yes |
| REV-003 Nothing waits forever | No |
| REV-004 stdout belongs to the MCP protocol | Yes |
| REV-005 No panic on a request path | Yes |
| REV-006 Windows, Linux and macOS | No |
| REV-007 Messages to the agent are actionable | No |
| REV-008 Formatted and linted code | No |
| REV-009 Docs follow the change | No |

### `solid` — paths ["src/**"]

| Rule | Blocks |
| --- | --- |
| SOLID-S One responsibility per module | No |
| SOLID-O Open for extension, closed for modification | No |
| SOLID-L Substitution without surprise | No |
| SOLID-I Small traits, defined by the consumer | No |
| SOLID-D Depend on abstractions | Yes |

To change a rule, edit its section in the `SKILL.md`. To add one, add a `## ` section with an id and a title; `severity: error` on the first line of the body makes it blocking.

## Approved exceptions

A reviewed false positive goes in `exceptions` in `.aurumcode/config.yml`, with the exact rule and path, owner, reason and expiry. It stops applying on its own at the date.

| Rule | File | Reason | Expires |
| --- | --- | --- | --- |
| `analysis/hardcoded-secret` | `src/bao.rs` | `ENV_WRAPPING_TOKEN` and `ENV_TOKEN` hold environment variable names, not secrets | 2027-04-13 |

## Running it locally

With the AurumCode CLI (Go 1.27 or its Docker image), at the repository root:

```bash
aurumcode review --base origin/main --seguranca
```

The limits of AurumCode v2.0.0 met while adopting it (rule catalog budget, reserved concurrency group, SARIF job) were fixed in v2.1.0 ([Mpaape/AurumCode#179](https://github.com/Mpaape/AurumCode/issues/179)).

Without `LLM_API_KEY` and `LLM_BASE_URL` only the deterministic analysis runs; without `gitleaks` and `semgrep` on the `PATH` those scanners are reported as inconclusive. See [AurumCode getting started](https://github.com/Mpaape/AurumCode/blob/v2.1.0/docs/getting-started.md).
