//! Handing over a secret in the chat. The user types /kh <value>; the prompt
//! hook keeps the value in the session's own corner of the vault and stops
//! the line before it reaches the model. The agent gets a kh:// reference,
//! never the value.
//!
//! `+typed=<line>` is khcall playing the chat client: it runs the hook
//! (`keyholder-mcp stash --hook`) with that line, as Claude Code does.

use std::sync::LazyLock;

use regex::Regex;

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "handover",
    about: "/kh: a value given in the chat, its expiry, its privacy, other lines untouched",
    needs: &["curl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl"),
    ],
    image: None,
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-give",
            run: give,
        },
        Case {
            id: "02-expiry",
            run: expiry,
        },
        Case {
            id: "03-private",
            run: private,
        },
        Case {
            id: "04-other-lines",
            run: other_lines,
        },
    ],
};

/// What the user types in the chat. Fake, like every value in the tutorials.
const TYPED: &str = "pw-fake-typed-in-the-chat";
const TYPED_LINE: &str = "+typed=/kh pw-fake-typed-in-the-chat";
const USE_LAST: &str = r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{kh://LAST}}","http://127.0.0.1:18080/"]}"#;

static REFERENCE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new("kh://[a-z0-9]{8}").ok());

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    t.quiet(&t.admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/dev",
        "API_TOKEN=tok-fake-not-a-real-secret",
    ]))?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    Ok(())
}

fn give(t: &mut Ctx) -> Result<()> {
    t.step("The user types /kh <value>; the agent lists it and uses it by reference")?;
    t.session(
        "my-project-read",
        "1h",
        &[TYPED_LINE, "keyholder_list", "keyholder_run", USE_LAST],
    )?;
    let saw = t.server_saw(&format!("Bearer {TYPED}"));
    t.note(&format!(
        "Did the API receive the value the user typed? {saw}"
    ))
}

fn expiry(t: &mut Ctx) -> Result<()> {
    t.step("A temporary value lasts KEYHOLDER_TEMP_TTL (here 3 seconds), then it is gone")?;
    t.session_with(
        &["my-project-read"],
        "1h",
        &[("KEYHOLDER_TEMP_TTL", "3s")],
        &[
            TYPED_LINE,
            "+wait=5s",
            "keyholder_run",
            USE_LAST,
            "keyholder_list",
        ],
    )
}

fn private(t: &mut Ctx) -> Result<()> {
    t.step(
        "The value belongs to the session that received it: another session cannot list or use it",
    )?;
    t.session("my-project-read", "1h", &[TYPED_LINE, "keyholder_list"])?;
    let id = REFERENCE
        .as_ref()
        .and_then(|re| re.find(&t.last.stdout))
        .map(|found| found.as_str().to_owned())
        .ok_or("the first session did not list a kh:// reference")?;
    t.note("A second session, with its own token, tries the reference of the first:")?;
    let wrapped = t.wrapped_token("my-project-read", "1h")?;
    let call = |reference: &str| {
        format!(
            r#"{{"command":"curl","args":["-sS","-H","X-Pass: {{{{{reference}}}}}","http://127.0.0.1:18080/"]}}"#
        )
    };
    t.show_as(
        &format!(
            "BAO_WRAPPING_TOKEN=<another wrapped token> khcall keyholder_list keyholder_run '{}'",
            call("kh://<id>")
        ),
        &Ctx::khcall(&wrapped, &["keyholder_list", "keyholder_run", &call(&id)]),
    )
}

fn other_lines(t: &mut Ctx) -> Result<()> {
    t.step(
        "Only a /kh line is held back; a /kh line is never sent on, even when it cannot be kept",
    )?;
    t.session(
        "my-project-read",
        "1h",
        &["+typed=explain what this repository does", "+typed=/kh"],
    )?;
    t.note(
        "With no session to take the value (the agent is not running), the line is still stopped:",
    )?;
    // The hook called on its own, for a project no session belongs to.
    let prompt = format!(r#"{{"prompt":"/kh {TYPED}"}}"#);
    t.show_as(
        &format!("echo '{prompt}' | keyholder-mcp stash --hook"),
        &Cmd::new("keyholder-mcp", &["stash", "--hook"])
            .stdin(&prompt)
            .env("CLAUDE_PROJECT_DIR", t.work().join("no-session")),
    )
}
