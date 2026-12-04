//! Secrets made when they are used. OpenBao's engines can create a value
//! for each request: a one-time code, a certificate for a name. The agent
//! references the engine's path; the value exists for that run.

use crate::harness::{Case, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "engines",
    about: "a one-time code (TOTP) and a certificate issued for one run, by reference",
    needs: &["curl", "openssl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl,openssl"),
        ("KEYHOLDER_DYNAMIC", "totp/code/my-app,pki/issue/agent"),
    ],
    image: None,
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-one-time-code",
            run: one_time_code,
        },
        Case {
            id: "02-certificate",
            run: certificate,
        },
    ],
};

/// What the agent's session may do: read a code, ask for a certificate,
/// and give back what it was lent.
const POLICY: &str = r#"path "totp/code/my-app" { capabilities = ["read"] }
path "pki/issue/agent" { capabilities = ["update"] }
path "sys/leases/revoke" { capabilities = ["update"] }
"#;

/// The policies of the agent's session: the project's secrets and the two
/// engine paths.
const SESSION: &[&str] = &["my-project-read", "engines"];

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    t.quiet(&t.admin(&["policy", "write", "engines", "-"]).stdin(POLICY))?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    Ok(())
}

fn one_time_code(t: &mut Ctx) -> Result<()> {
    t.step("A one-time code: the seed stays in the vault, the agent uses the code of the moment")?;
    t.show_admin(&["secrets", "enable", "totp"])?;
    t.show_admin(&[
        "write",
        "totp/keys/my-app",
        "generate=true",
        "exported=false",
        "issuer=Example",
        "account_name=agent@example.test",
    ])?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: OTP {{bao://totp/code/my-app#code}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    // The human checks the code the API received against the vault.
    let received = t.api_received();
    let code = received.strip_prefix("OTP ").unwrap_or_default();
    let valid = t
        .run(&t.admin(&[
            "write",
            "-field=valid",
            "totp/code/my-app",
            &format!("code={code}"),
        ]))
        .is_ok_and(|done| done.stdout.trim() == "true");
    t.note(&format!(
        "Was the code the API received the valid one at that moment? {}",
        if valid { "yes" } else { "no" }
    ))
}

fn certificate(t: &mut Ctx) -> Result<()> {
    t.step("A certificate issued for the name the agent asks, for one run")?;
    t.show_admin(&["secrets", "enable", "pki"])?;
    t.quiet(&t.admin(&["secrets", "tune", "-max-lease-ttl=2h", "pki"]))?;
    t.quiet(&t.admin(&[
        "write",
        "pki/root/generate/internal",
        "common_name=example.test",
        "ttl=2h",
    ]))?;
    t.quiet(&t.admin(&[
        "write",
        "pki/roles/agent",
        "allowed_domains=example.test",
        "allow_subdomains=true",
        "generate_lease=true",
        "max_ttl=1h",
    ]))?;
    t.note("The human also creates a root certificate and a role named agent, limited to names under example.test (not shown).")?;
    t.note("The parameters go after the path, as in a URL. The certificate and its key come from the same answer; here the certificate goes to a file and openssl reads who it was issued to.")?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "keyholder_run",
            r#"{"command":"openssl","args":["x509","-in","{{file:CERT}}","-noout","-subject","-nameopt","RFC2253"],"files":{"CERT":"{{bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate}}"}}"#,
        ],
    )
}
