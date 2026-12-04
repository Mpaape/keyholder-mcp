//! Masking and its limit: the value is hidden in stdout and stderr, as it is
//! and in the encodings programs commonly print; a value transformed some
//! other way is not. This is why the allow list matters.

use crate::harness::{Case, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "masking",
    about: "a reflected value is masked, in base64 too; an allowed interpreter can still escape the mask",
    needs: &["curl", "python3"],
    // python3 is allowed here ONLY to demonstrate the limit. Never allow an
    // interpreter in real use.
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl,python3"),
    ],
    image: None,
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-reflected",
            run: reflected,
        },
        Case {
            id: "02-encoded",
            run: encoded,
        },
        Case {
            id: "03-limit",
            run: limit,
        },
    ],
};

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

fn reflected(t: &mut Ctx) -> Result<()> {
    t.step("The API reflects the header back: the agent sees the reference, not the value")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    let saw = t.server_saw("Bearer tok-fake-not-a-real-secret");
    t.note(&format!("Did the API receive the stored token? {saw}"))?;
    t.note("stderr is masked the same way (covered by the runner tests).")
}

fn encoded(t: &mut Ctx) -> Result<()> {
    t.step("The value in base64 is masked too")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"python3","args":["-c","import base64,sys; print(base64.b64encode(sys.argv[1].encode()).decode())","{{vault://my-project/dev/API_TOKEN}}"]}"#,
        ],
    )?;
    t.note("The command printed the token in base64 and the agent still reads the label. The same holds for hexadecimal, for URL encoding and for the token inside a longer base64 text, such as an HTTP Basic header.")
}

fn limit(t: &mut Ctx) -> Result<()> {
    t.step("LIMIT: an allowed interpreter can transform the value in a way no mask knows")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"python3","args":["-c","import sys; print(sys.argv[1][::-1])","{{vault://my-project/dev/API_TOKEN}}"]}"#,
        ],
    )?;
    // Undo the transformation on what the agent actually received.
    let result: serde_json::Value = serde_json::from_str(&t.last.stdout)?;
    let reversed: String = result["stdout"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .rev()
        .collect();
    t.note(&format!(
        "Read backwards: {reversed} (the fake token, unmasked)"
    ))
}
