//! Masking and its limit: the value is hidden in stdout and stderr; an
//! encoded value is not. This is why the allow list matters.

use base64::Engine as _;

use crate::harness::{Case, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "masking",
    about: "a reflected value is masked; an allowed interpreter escapes the mask",
    needs: &["curl", "python3"],
    // python3 is allowed here ONLY to demonstrate the limit. Never allow an
    // interpreter in real use.
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl,python3"),
    ],
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-reflected",
            run: reflected,
        },
        Case {
            id: "02-limit-encoded",
            run: limit_encoded,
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

fn limit_encoded(t: &mut Ctx) -> Result<()> {
    t.step("LIMIT: an allowed interpreter can encode the value and escape the mask")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"python3","args":["-c","import base64,sys; print(base64.b64encode(sys.argv[1].encode()).decode())","{{vault://my-project/dev/API_TOKEN}}"]}"#,
        ],
    )?;
    // Decode what the agent actually received, from the recorded stdout.
    let result: serde_json::Value = serde_json::from_str(&t.last.stdout)?;
    let encoded = result["stdout"].as_str().unwrap_or_default().trim();
    let decoded = base64::engine::general_purpose::STANDARD.decode(encoded)?;
    t.note(&format!(
        "Decoded: {} (the fake token, unmasked)",
        String::from_utf8_lossy(&decoded)
    ))
}
