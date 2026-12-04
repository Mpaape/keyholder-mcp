//! Guardrails: the project scope, the command allow list and the
//! environment filter, each refusing what it should.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "guardrails",
    about: "the scope, the allow list, reserved variables, the vault token and the child",
    needs: &["curl", "printenv"],
    // printenv is allowed here ONLY to prove that the vault token does not
    // reach the child process. Never allow printenv, env, sh, bash or python
    // in real use.
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl,printenv"),
    ],
    image: None,
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-scope",
            run: scope,
        },
        Case {
            id: "02-allow-list",
            run: allow_list,
        },
        Case {
            id: "03-reserved-env",
            run: reserved_env,
        },
        Case {
            id: "04-child-env",
            run: child_env,
        },
    ],
};

fn setup(t: &mut Ctx) -> Result<()> {
    t.quiet(&t.admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/dev",
        "API_TOKEN=tok-fake-not-a-real-secret",
    ]))?;
    t.quiet(&t.admin(&[
        "kv",
        "put",
        "-mount=secret",
        "other-project/prod",
        "DB_PASSWORD=pw-fake-other",
    ]))?;
    // A broad policy on purpose: the scope check must hold even when the
    // vault would allow the read.
    t.quiet(
        &t.admin(&["policy", "write", "broad-read", "-"])
            .stdin("path \"secret/*\" { capabilities = [\"read\", \"list\"] }\n"),
    )?;
    Ok(())
}

fn scope(t: &mut Ctx) -> Result<()> {
    t.step("Only the project scope is listed and usable, even with a broad policy")?;
    t.session(
        "broad-read",
        "1h",
        &[
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","X-Pass: {{vault://other-project/prod/DB_PASSWORD}}","http://127.0.0.1:9/"]}"#,
        ],
    )
}

fn allow_list(t: &mut Ctx) -> Result<()> {
    t.step("Commands outside the list, with a path or with a placeholder are refused")?;
    t.session(
        "broad-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"sh","args":["-c","echo hi"]}"#,
            "keyholder_run",
            r#"{"command":"/usr/bin/curl","args":["--version"]}"#,
            "keyholder_run",
            r#"{"command":"{{vault://my-project/dev/API_TOKEN}}"}"#,
        ],
    )
}

fn reserved_env(t: &mut Ctx) -> Result<()> {
    t.step("The agent cannot set BAO_*, VAULT_* or KEYHOLDER_* variables")?;
    t.session(
        "broad-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["--version"],"env":{"BAO_ADDR":"http://attacker.example.com"}}"#,
        ],
    )
}

fn child_env(t: &mut Ctx) -> Result<()> {
    t.step("The vault token never reaches the child process")?;
    t.note("The server itself was started with BAO_TOKEN set below; the child must not see it.")?;
    let call = r#"{"command":"printenv","args":["BAO_TOKEN"]}"#;
    let wrapped = t.wrapped_token("broad-read", "1h")?;
    let cmd: Cmd = Ctx::khcall(&wrapped, &["keyholder_run", call]).env("BAO_TOKEN", &t.root_token);
    t.show_as(
        &format!("BAO_TOKEN=<root token> BAO_WRAPPING_TOKEN=<wrapped token> khcall keyholder_run '{call}'"),
        &cmd,
    )?;
    t.note("printenv exits 1 and prints nothing: BAO_TOKEN is not set in the child process.")
}
