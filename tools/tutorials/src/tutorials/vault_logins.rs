//! Logging in to the vault. Besides a ready token, Keyholder can open its
//! session with a login method: AppRole (with the secret id as it is or
//! wrapped), or a user and a password. Each run here is against a real
//! OpenBao; the JWT, Kubernetes and certificate methods make the same kind
//! of call and are covered by the unit tests.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "vault-logins",
    about: "a session opened by AppRole (plain and wrapped) and by user and password",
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
            id: "01-approle",
            run: approle,
        },
        Case {
            id: "02-approle-wrapped",
            run: approle_wrapped,
        },
        Case {
            id: "03-userpass",
            run: userpass,
        },
    ],
};

const CALL_API: &str = r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#;
const SECRET_ID_PATH: &str = "auth/approle/role/agent/secret-id";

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

/// The id of the role: an identifier, not a secret.
fn role_id(t: &Ctx) -> Result<String> {
    t.quiet(&t.admin(&["read", "-field=role_id", "auth/approle/role/agent/role-id"]))
}

fn approle(t: &mut Ctx) -> Result<()> {
    t.step("AppRole: the human creates a role; Keyholder logs in with its two ids")?;
    t.show_admin(&["auth", "enable", "approle"])?;
    t.show_admin(&[
        "write",
        "auth/approle/role/agent",
        "token_policies=my-project-read",
        "token_ttl=1h",
        "token_max_ttl=1h",
        "secret_id_ttl=10m",
    ])?;
    let role = role_id(t)?;
    let secret = t.quiet(&t.admin(&["write", "-f", "-field=secret_id", SECRET_ID_PATH]))?;
    t.note("The human reads the role id and creates a secret id, outside the chat. The records show them by name.")?;
    t.show_as(
        &format!("BAO_ROLE_ID=<role id> BAO_SECRET_ID=<secret id> khcall keyholder_status keyholder_run '{CALL_API}'"),
        &Cmd::new("khcall", &["keyholder_status", "keyholder_run", CALL_API])
            .env("BAO_ROLE_ID", role)
            .env("BAO_SECRET_ID", secret),
    )?;
    let saw = t.server_saw("Bearer tok-fake-not-a-real-secret");
    t.note(&format!("Did the API receive the stored token? {saw}"))
}

fn approle_wrapped(t: &mut Ctx) -> Result<()> {
    t.step("AppRole with a wrapped secret id: single use, like a wrapped token")?;
    let role = role_id(t)?;
    let wrapped = t.quiet(&t.admin(&[
        "write",
        "-f",
        "-wrap-ttl=5m",
        "-field=wrapping_token",
        SECRET_ID_PATH,
    ]))?;
    let session = Cmd::new("khcall", &["keyholder_status"])
        .env("BAO_ROLE_ID", role)
        .env("BAO_WRAPPING_TOKEN", wrapped);
    t.show_as(
        "BAO_ROLE_ID=<role id> BAO_WRAPPING_TOKEN=<wrapped secret id> khcall keyholder_status",
        &session,
    )?;
    t.show_as(
        "BAO_ROLE_ID=<role id> BAO_WRAPPING_TOKEN=<same wrapped secret id> khcall keyholder_status",
        &session,
    )
}

fn userpass(t: &mut Ctx) -> Result<()> {
    t.step("A user and a password; a wrong password is refused by name")?;
    t.show_admin(&["auth", "enable", "userpass"])?;
    t.show_admin(&[
        "write",
        "auth/userpass/users/ana",
        "password=pw-fake-ana-login",
        "token_policies=my-project-read",
        "token_ttl=1h",
    ])?;
    t.show_as(
        "BAO_USERNAME=ana BAO_PASSWORD=<password> khcall keyholder_status keyholder_list",
        &Cmd::new("khcall", &["keyholder_status", "keyholder_list"])
            .env("BAO_USERNAME", "ana")
            .env("BAO_PASSWORD", "pw-fake-ana-login"),
    )?;
    t.show_as(
        "BAO_USERNAME=ana BAO_PASSWORD=<a wrong password> khcall keyholder_status",
        &Cmd::new("khcall", &["keyholder_status"])
            .env("BAO_USERNAME", "ana")
            .env("BAO_PASSWORD", "pw-fake-wrong"),
    )
}
