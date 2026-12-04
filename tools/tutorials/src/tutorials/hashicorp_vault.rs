//! HashiCorp Vault as the vault. OpenBao began as a fork of Vault and the
//! two speak the same HTTP API, so Keyholder works with either. This
//! tutorial runs it against a real Vault, in its official container image:
//! a stored secret, a value handed over in the chat, and a certificate made
//! for one run.
//!
//! The `bao` command line is used for the human's side here too: it talks
//! to a Vault server the same way.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial, VAULT_PORT};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "hashicorp-vault",
    about: "the same three things against a real HashiCorp Vault: a secret, /kh, a certificate",
    needs: &["docker", "curl", "openssl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl,openssl"),
        ("KEYHOLDER_DYNAMIC", "pki/issue/agent"),
    ],
    image: None,
    // The vault of this tutorial is the container started in setup.
    dev_vault: false,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-secret",
            run: secret,
        },
        Case {
            id: "02-handover",
            run: handover,
        },
        Case {
            id: "03-certificate",
            run: certificate,
        },
    ],
};

/// The server under test, by exact version.
const IMAGE: &str = "hashicorp/vault:2.2.2";

const POLICY: &str = r#"path "pki/issue/agent" { capabilities = ["update"] }
path "sys/leases/revoke" { capabilities = ["update"] }
"#;

/// The policies of the agent's session.
const SESSION: &[&str] = &["my-project-read", "issue"];

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    let publish = format!("127.0.0.1:{VAULT_PORT}:8200");
    t.container(
        IMAGE,
        &[
            "--publish",
            &publish,
            "--env",
            "VAULT_DEV_ROOT_TOKEN_ID=root-dev",
            "--cap-add",
            "IPC_LOCK",
        ],
    )?;
    let status = t.admin(&["status"]);
    t.wait_for("HashiCorp Vault", "docker.log", |ctx| {
        ctx.run(&status).is_ok_and(|done| done.code == 0)
    })?;
    t.quiet(&t.admin(&["policy", "write", "issue", "-"]).stdin(POLICY))?;
    Ok(())
}

fn secret(t: &mut Ctx) -> Result<()> {
    t.step("A secret stored in HashiCorp Vault, listed and used by reference")?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/dev",
        "API_TOKEN=tok-fake-not-a-real-secret",
    ])?;
    t.show_admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ])?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "keyholder_status",
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    let saw = t.server_saw("Bearer tok-fake-not-a-real-secret");
    t.note(&format!("Did the API receive the stored token? {saw}"))
}

fn handover(t: &mut Ctx) -> Result<()> {
    t.step("A value typed as /kh is kept in the session's cubbyhole in Vault")?;
    t.session_with(
        SESSION,
        "1h",
        &[],
        &[
            "+typed=/kh pw-fake-typed-in-the-chat",
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{kh://LAST}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    let saw = t.server_saw("Bearer pw-fake-typed-in-the-chat");
    t.note(&format!(
        "Did the API receive the value the user typed? {saw}"
    ))
}

fn certificate(t: &mut Ctx) -> Result<()> {
    t.step("A certificate issued by Vault's PKI engine for one run, and revoked after it")?;
    t.show_admin(&["secrets", "enable", "pki"])?;
    t.quiet(&t.admin(&["secrets", "tune", "-max-lease-ttl=2h", "pki"]))?;
    t.quiet(&t.admin(&[
        "write",
        "pki/root/generate/internal",
        "common_name=example.test",
        "ttl=2h",
    ]))?;
    let role: Cmd = t.admin(&[
        "write",
        "pki/roles/agent",
        "allowed_domains=example.test",
        "allow_subdomains=true",
        "generate_lease=true",
        "max_ttl=1h",
    ]);
    t.quiet(&role)?;
    t.note("The human also creates a root certificate and a role named agent, limited to names under example.test (not shown).")?;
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
