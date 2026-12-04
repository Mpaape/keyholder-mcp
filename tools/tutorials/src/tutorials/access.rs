//! Temporary access: a wrapped token works once, a session ends when its
//! token expires, without a token the tools fail predictably, and the
//! token's expiry revokes the leases it created.

use std::time::Duration;

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "access",
    about: "single-use wrapped token, expiry mid-session, no token, leases that end with the token",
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
            id: "01-single-use",
            run: single_use,
        },
        Case {
            id: "02-expiry",
            run: expiry,
        },
        Case {
            id: "03-no-token",
            run: no_token,
        },
        Case {
            id: "04-lease-expiry",
            run: lease_expiry,
        },
    ],
};

const CALL_API: &str = r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#;

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    let admin = |t: &Ctx, args: &[&str]| t.quiet(&t.admin(args)).map(drop);
    admin(
        t,
        &[
            "kv",
            "put",
            "-mount=secret",
            "my-project/dev",
            "API_TOKEN=tok-fake-not-a-real-secret",
        ],
    )?;
    admin(
        t,
        &[
            "policy",
            "write",
            "my-project-read",
            "deploy/policy-project-read.hcl",
        ],
    )?;
    // A PKI mount whose certificates carry a lease: a secret with a lifetime
    // of its own, issued without any external service.
    admin(t, &["secrets", "enable", "pki"])?;
    admin(t, &["secrets", "tune", "-max-lease-ttl=2h", "pki"])?;
    admin(
        t,
        &[
            "write",
            "pki/root/generate/internal",
            "common_name=example.test",
            "ttl=2h",
        ],
    )?;
    admin(
        t,
        &[
            "write",
            "pki/roles/agent",
            "allowed_domains=example.test",
            "allow_subdomains=true",
            "generate_lease=true",
            "max_ttl=1h",
        ],
    )?;
    t.quiet(
        &t.admin(&["policy", "write", "pki-issue", "-"])
            .stdin("path \"pki/issue/agent\" { capabilities = [\"update\"] }\n"),
    )?;
    Ok(())
}

/// How many leases OpenBao holds under a path.
fn leases(t: &Ctx, prefix: &str) -> usize {
    let lookup = format!("sys/leases/lookup/{prefix}");
    let Ok(done) = t.run(&t.admin(&["list", "-format=json", &lookup])) else {
        return 0;
    };
    if done.code != 0 {
        return 0;
    }
    serde_json::from_str::<Vec<serde_json::Value>>(&done.stdout).map_or(0, |keys| keys.len())
}

fn single_use(t: &mut Ctx) -> Result<()> {
    t.step("A wrapped token opens one session; reusing it fails")?;
    let wrapped = t.wrapped_token("my-project-read", "1h")?;
    let status = Ctx::khcall(&wrapped, &["keyholder_status"]);
    t.show_as(
        "BAO_WRAPPING_TOKEN=<wrapped token> khcall keyholder_status",
        &status,
    )?;
    t.show_as(
        "BAO_WRAPPING_TOKEN=<same wrapped token> khcall keyholder_status",
        &status,
    )
}

fn expiry(t: &mut Ctx) -> Result<()> {
    t.step("A 5-second token: the call works, then the same session is refused")?;
    t.session(
        "my-project-read",
        "5s",
        &[
            "keyholder_run",
            CALL_API,
            "+wait=7s",
            "keyholder_status",
            "keyholder_run",
            CALL_API,
        ],
    )
}

fn no_token(t: &mut Ctx) -> Result<()> {
    t.step("Without a token the server starts, explains, and refuses")?;
    t.show_as(
        "env -u BAO_TOKEN -u BAO_WRAPPING_TOKEN khcall keyholder_status keyholder_list",
        &Cmd::new("khcall", &["keyholder_status", "keyholder_list"])
            .env_remove("BAO_TOKEN")
            .env_remove("BAO_WRAPPING_TOKEN"),
    )
}

fn lease_expiry(t: &mut Ctx) -> Result<()> {
    t.step(
        "A 5-second token creates a 1-hour lease; when the token expires, the lease goes with it",
    )?;
    let token = t.quiet(&t.admin(&[
        "token",
        "create",
        "-policy=pki-issue",
        "-ttl=5s",
        "-explicit-max-ttl=5s",
        "-field=token",
    ]))?;
    // A certificate with a 1-hour lease, issued with that token; the command
    // prints the lease ID.
    let issue = [
        "write",
        "-field=lease_id",
        "pki/issue/agent",
        "common_name=agent.example.test",
        "ttl=1h",
    ];
    t.show_as(
        &format!("BAO_TOKEN=<5-second token> bao {}", issue.join(" ")),
        &Cmd::new("bao", &issue).env("BAO_TOKEN", &token).then_echo(),
    )?;
    let before = leases(t, "pki/issue/agent");
    t.note(&format!(
        "Leases under pki/issue/agent before the token expires: {before}"
    ))?;
    std::thread::sleep(Duration::from_secs(7));
    t.show_as(
        "BAO_TOKEN=<5-second token> bao token lookup",
        &Cmd::new("bao", &["token", "lookup"]).env("BAO_TOKEN", &token),
    )?;
    let after = leases(t, "pki/issue/agent");
    t.note(&format!(
        "Leases under pki/issue/agent after the token expired: {after}"
    ))
}
