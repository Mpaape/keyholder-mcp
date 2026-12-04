//! Cloud credentials. The agent runs the AWS CLI with a credential created
//! for that one run and revoked after it, and runs gcloud with an access
//! token it never sees.
//!
//! AWS is emulated locally with moto (`pip install "moto[server]"`); OpenBao
//! uses its real AWS secrets plugin. On top of the common requirements this
//! tutorial needs `aws`, `gcloud`, `moto_server`, and `KH_AWS_PLUGIN`
//! pointing at the openbao-plugin-secrets-aws binary for this system.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial, quote};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "cloud",
    about: "AWS credentials made for one run and revoked after it; a gcloud token from a file",
    needs: &["aws", "gcloud", "moto_server"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "aws,gcloud"),
        ("KEYHOLDER_DYNAMIC", "aws/creds/deploy"),
    ],
    image: None,
    dev_vault: true,
    prepare: Some(prepare),
    setup,
    cases: &[
        Case {
            id: "01-engine",
            run: engine,
        },
        Case {
            id: "02-list",
            run: list,
        },
        Case {
            id: "03-aws",
            run: aws,
        },
        Case {
            id: "04-not-allowed",
            run: not_allowed,
        },
        Case {
            id: "05-gcloud",
            run: gcloud,
        },
    ],
};

const MOTO_PORT: u16 = 15000;
const MOTO: &str = "http://127.0.0.1:15000";

/// The dev server registers the plugins found in this directory at start.
fn prepare(t: &mut Ctx) -> Result<()> {
    let plugin = std::env::var_os("KH_AWS_PLUGIN")
        .filter(|path| std::path::Path::new(path).is_file())
        .ok_or("set KH_AWS_PLUGIN to the openbao-plugin-secrets-aws binary")?;
    let plugins = t.work().join("plugins");
    std::fs::create_dir_all(&plugins)?;
    std::fs::copy(plugin, plugins.join("openbao-plugin-secrets-aws"))?;
    t.vault_args = vec![format!("-dev-plugin-dir={}", plugins.display())];
    Ok(())
}

fn setup(t: &mut Ctx) -> Result<()> {
    t.spawn(
        &Cmd::new("moto_server", &["-p", &MOTO_PORT.to_string()]),
        "moto.log",
    )?;
    t.wait_for("the AWS emulator", "moto.log", |_| answers(MOTO_PORT))?;
    t.quiet(&t.admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/gcp",
        "ACCESS_TOKEN=tok-fake-gcp-access-token",
    ]))?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-cloud",
        "deploy/policy-cloud.hcl",
    ]))?;
    Ok(())
}

/// Whether an HTTP server answers on a local port.
fn answers(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut first = [0u8; 1];
    stream.write_all(b"GET / HTTP/1.0\r\n\r\n").is_ok()
        && stream.read(&mut first).is_ok_and(|n| n > 0)
}

/// One session with both policies: the project's KV and the cloud paths.
fn cloud_session(t: &mut Ctx, calls: &[&str]) -> Result<()> {
    let wrapped = t.wrapped_token_with(&["my-project-read", "my-project-cloud"], "1h")?;
    t.show_as(
        &format!("BAO_WRAPPING_TOKEN=<wrapped token> khcall {}", quote(calls)),
        &Ctx::khcall(&wrapped, calls),
    )
}

/// The human looks inside the emulator with its own (fake) root keys, never
/// with the agent's.
fn emulator(args: &[&str]) -> Cmd {
    let mut all = vec!["--endpoint-url", MOTO];
    all.extend(args);
    Cmd::new("aws", &all)
        .env("AWS_ACCESS_KEY_ID", "moto-root")
        .env("AWS_SECRET_ACCESS_KEY", "moto-root-secret")
        .env("AWS_DEFAULT_REGION", "us-east-1")
}

fn engine(t: &mut Ctx) -> Result<()> {
    t.step("The human enables the AWS secrets engine and a role (outside the chat)")?;
    t.show_admin(&[
        "secrets",
        "enable",
        "-path=aws",
        "openbao-plugin-secrets-aws",
    ])?;
    t.show_admin(&[
        "write",
        "aws/config/root",
        "access_key=moto-root",
        "secret_key=moto-root-secret",
        "region=us-east-1",
        &format!("iam_endpoint={MOTO}"),
        &format!("sts_endpoint={MOTO}"),
    ])?;
    t.show_admin(&[
        "write",
        "aws/roles/deploy",
        "credential_type=iam_user",
        r#"policy_document={"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:GetCallerIdentity","Resource":"*"}]}"#,
    ])?;
    t.note("The emulator's root keys are fake. With real AWS they are an IAM user that may create users; the agent never gets them.")
}

fn list(t: &mut Ctx) -> Result<()> {
    t.step("The agent sees the dynamic path and how to use it, not a credential")?;
    cloud_session(t, &["keyholder_list"])
}

fn aws(t: &mut Ctx) -> Result<()> {
    t.step("The agent runs the AWS CLI with a credential made for this run")?;
    cloud_session(
        t,
        &[
            "keyholder_run",
            r#"{"command":"aws","args":["--endpoint-url","http://127.0.0.1:15000","sts","get-caller-identity","--query","Arn","--output","text"],"env":{"AWS_DEFAULT_REGION":"us-east-1"},"credentials":["aws:aws/creds/deploy"]}"#,
        ],
    )?;
    let users = t
        .run(&emulator(&[
            "iam",
            "list-users",
            "--query",
            "length(Users)",
            "--output",
            "text",
        ]))
        .map(|done| done.stdout.trim_end_matches('\n').to_owned())
        .unwrap_or_default();
    t.note(&format!(
        "IAM users left in AWS after the run (checked by the human): {users}"
    ))?;
    t.note("Keyholder revoked the lease when aws exited, and OpenBao deleted the user it had created for the run.")
}

fn not_allowed(t: &mut Ctx) -> Result<()> {
    t.step("A dynamic path outside KEYHOLDER_DYNAMIC is refused before any read")?;
    cloud_session(
        t,
        &[
            "keyholder_run",
            r#"{"command":"aws","args":["sts","get-caller-identity"],"credentials":["aws:aws/creds/admin"]}"#,
        ],
    )
}

fn gcloud(t: &mut Ctx) -> Result<()> {
    t.step("gcloud reads an access token from a file it gets for this run only")?;
    // The GCP secrets plugin needs a real Google project, so this case keeps
    // a fake token in the KV. "credentials": ["gcp:gcp/roleset/<name>/token"]
    // does the same with a token the plugin creates.
    cloud_session(
        t,
        &[
            "keyholder_run",
            r#"{"command":"gcloud","args":["auth","print-access-token"],"env":{"CLOUDSDK_CONFIG":"/tmp/keyholder-tutorial-gcloud","CLOUDSDK_CORE_DISABLE_PROMPTS":"1"},"files":{"CLOUDSDK_AUTH_ACCESS_TOKEN_FILE":"{{vault://my-project/gcp/ACCESS_TOKEN}}"}}"#,
        ],
    )
}
