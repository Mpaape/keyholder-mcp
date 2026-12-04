//! Quickstart: store a secret, issue a wrapped token, let an agent list and
//! use it, and check that the value never comes back.

use crate::harness::{Case, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "quickstart",
    about: "store a secret, open a session, use it masked, a credential file as an argument",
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
            id: "01-store",
            run: store,
        },
        Case {
            id: "02-session",
            run: session,
        },
        Case {
            id: "03-run",
            run: call_api,
        },
        Case {
            id: "04-file",
            run: file,
        },
    ],
};

const TOKEN_HEADER: &str = "Bearer tok-fake-not-a-real-secret";

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()
}

fn store(t: &mut Ctx) -> Result<()> {
    t.step("The human stores a secret and a read policy (outside the chat)")?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/dev",
        "API_TOKEN=tok-fake-not-a-real-secret",
        "API_URL=http://127.0.0.1:18080/health",
    ])?;
    t.show_admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ])
}

fn session(t: &mut Ctx) -> Result<()> {
    t.step("The agent sees the tools, the session and the reference names")?;
    t.session("my-project-read", "1h", &["-tools"])?;
    t.session(
        "my-project-read",
        "1h",
        &["keyholder_status", "keyholder_list"],
    )
}

fn call_api(t: &mut Ctx) -> Result<()> {
    t.step("The agent calls an API with the token; the value is masked")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","{{vault://my-project/dev/API_URL}}"]}"#,
        ],
    )?;
    let saw = t.server_saw(TOKEN_HEADER);
    t.note(&format!("Did the API receive the stored token? {saw}"))
}

fn file(t: &mut Ctx) -> Result<()> {
    t.step("A tool that takes a credential file as an argument: {{file:VAR}}")?;
    // curl -K reads its options from a file; the file holds the header with
    // the token, exists only during the run, and {{file:CFG}} is its path.
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-K","{{file:CFG}}","http://127.0.0.1:18080/"],"files":{"CFG":"header = \"Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}\""}}"#,
        ],
    )?;
    let saw = t.server_saw(TOKEN_HEADER);
    t.note(&format!("Did the API receive the stored token? {saw}"))
}
