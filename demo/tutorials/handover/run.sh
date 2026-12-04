#!/usr/bin/env bash
# Tutorial: handing over a secret in the chat. The user types /kh <value>;
# the prompt hook keeps the value in the session's own corner of the vault
# and stops the line before it reaches the model. The agent gets a kh://
# reference, never the value.
#
# "+typed=<line>" is khcall playing the chat client: it runs the hook
# (keyholder-mcp stash --hook) with that line, as Claude Code does.
#   bash demo/tutorials/handover/run.sh all | --check
source "$(dirname "$0")/../lib.sh"

export KEYHOLDER_SCOPE=my-project KEYHOLDER_ALLOW=curl
CASES=(01-give 02-expiry 03-private 04-other-lines)
# What the user types in the chat. Fake, like every value in the tutorials.
TYPED=pw-fake-typed-in-the-chat

setup() {
  echo_server
  admin kv put -mount=secret my-project/dev API_TOKEN=tok-fake-not-a-real-secret >/dev/null
  admin policy write my-project-read deploy/policy-project-read.hcl >/dev/null
}

case_01-give() {
  step 01-give "The user types /kh <value>; the agent lists it and uses it by reference"
  session my-project-read 1h \
    "+typed=/kh $TYPED" \
    keyholder_list \
    keyholder_run '{"command":"curl","args":["-sS","-H","Authorization: Bearer {{kh://LAST}}","http://127.0.0.1:18080/"]}'
  note "Did the API receive the value the user typed? $(server_saw "Bearer $TYPED")"
}

case_02-expiry() {
  step 02-expiry "A temporary value lasts KEYHOLDER_TEMP_TTL (here 3 seconds), then it is gone"
  KEYHOLDER_TEMP_TTL=3s session my-project-read 1h \
    "+typed=/kh $TYPED" \
    +wait=5s \
    keyholder_run '{"command":"curl","args":["-sS","-H","Authorization: Bearer {{kh://LAST}}","http://127.0.0.1:18080/"]}' \
    keyholder_list
}

case_03-private() {
  step 03-private "The value belongs to the session that received it: another session cannot list or use it"
  session my-project-read 1h "+typed=/kh $TYPED" keyholder_list
  local id; id="$(grep -oE 'kh://[a-z0-9]{8}' "$WORK/stdout" | head -n1)"
  note "A second session, with its own token, tries the reference of the first:"
  local w; w="$(wrapped_token my-project-read 1h)"
  show_as "BAO_WRAPPING_TOKEN=<another wrapped token> khcall keyholder_list keyholder_run '{\"command\":\"curl\",\"args\":[\"-sS\",\"-H\",\"X-Pass: {{kh://<id>}}\",\"http://127.0.0.1:18080/\"]}'" \
    env BAO_WRAPPING_TOKEN="$w" khcall keyholder_list \
    keyholder_run "{\"command\":\"curl\",\"args\":[\"-sS\",\"-H\",\"X-Pass: {{$id}}\",\"http://127.0.0.1:18080/\"]}"
}

case_04-other-lines() {
  step 04-other-lines "Only a /kh line is held back; a /kh line is never sent on, even when it cannot be kept"
  session my-project-read 1h "+typed=explain what this repository does" "+typed=/kh"
  note "With no session to take the value (the agent is not running), the line is still stopped:"
  show_as "echo '{\"prompt\":\"/kh $TYPED\"}' | keyholder-mcp stash --hook" \
    hook_without_session
}

# The hook called on its own, for a project no session belongs to.
hook_without_session() {
  printf '{"prompt":"/kh %s"}' "$TYPED" | CLAUDE_PROJECT_DIR="$WORK/no-session" keyholder-mcp stash --hook
}

main "$@"
