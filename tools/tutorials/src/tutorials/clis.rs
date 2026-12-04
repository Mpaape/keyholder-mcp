//! gh, the AWS CLI and gcloud, run by the agent with credentials from the
//! vault. For each: the call works, and the commands that print the
//! credential (gh auth token, aws configure export-credentials, gcloud auth
//! print-access-token) show a label. Then the two ways a credential can
//! reach the agent without passing through a reference: a variable the
//! server inherited, and a login a command saved on disk.
//!
//! Everything runs in a container with fake services: the GitHub and Google
//! APIs are the echo server over TLS, AWS is moto. Every value is fake.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "clis",
    about: "gh, aws and gcloud with credentials from the vault; what they print; what they inherit or save",
    needs: &["gh", "aws", "gcloud", "moto_server"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "gh,aws,gcloud"),
        // gh calls a host other than github.com over HTTPS, as for GitHub
        // Enterprise: the echo server.
        ("GH_HOST", "127.0.0.1:18443"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("AWS_ENDPOINT_URL", "http://127.0.0.1:15000"),
        ("AWS_DEFAULT_REGION", "us-east-1"),
        ("AWS_PAGER", ""),
        (
            "CLOUDSDK_API_ENDPOINT_OVERRIDES_CLOUDRESOURCEMANAGER",
            "https://127.0.0.1:18443/",
        ),
        ("CLOUDSDK_CORE_DISABLE_PROMPTS", "1"),
        ("CLOUDSDK_COMPONENT_MANAGER_DISABLE_UPDATE_CHECK", "1"),
    ],
    image: Some(DOCKERFILE),
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-gh",
            run: gh,
        },
        Case {
            id: "02-aws",
            run: aws,
        },
        Case {
            id: "03-gcloud",
            run: gcloud,
        },
        Case {
            id: "04-inherited",
            run: inherited,
        },
        Case {
            id: "05-saved",
            run: saved,
        },
    ],
};

/// The machine of the tutorial: the three command-line tools at fixed
/// versions, each from its publisher (apt repositories signed by GitHub and
/// Google; the AWS installer checked against its digest, taken from a copy
/// whose signature by the AWS CLI team was verified), and moto.
const DOCKERFILE: &str = r#"FROM ubuntu:24.04
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ca-certificates curl unzip gnupg python3-venv \
 && install -d -m 0755 /etc/apt/keyrings \
 && curl -fsSLo /etc/apt/keyrings/githubcli.gpg https://cli.github.com/packages/githubcli-archive-keyring.gpg \
 && echo "deb [signed-by=/etc/apt/keyrings/githubcli.gpg] https://cli.github.com/packages stable main" > /etc/apt/sources.list.d/github-cli.list \
 && curl -fsSL https://packages.cloud.google.com/apt/doc/apt-key.gpg | gpg --dearmor -o /etc/apt/keyrings/cloud.google.gpg \
 && echo "deb [signed-by=/etc/apt/keyrings/cloud.google.gpg] https://packages.cloud.google.com/apt cloud-sdk main" > /etc/apt/sources.list.d/google-cloud-sdk.list \
 && apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends gh=2.106.1 google-cloud-cli=594.0.1-0 \
 && curl -fsSLo /tmp/aws.zip https://awscli.amazonaws.com/awscli-exe-linux-x86_64-2.43.3.zip \
 && echo "9308a3d27aa5f34985ed59ff79bfd29b5378d407eee9d507f86e8f8da5a17919  /tmp/aws.zip" | sha256sum -c - \
 && unzip -q /tmp/aws.zip -d /tmp \
 && /tmp/aws/install \
 && rm -rf /tmp/aws /tmp/aws.zip \
 && python3 -m venv /opt/moto \
 && /opt/moto/bin/pip install --no-cache-dir "moto[server]==5.2.4" \
 && ln -s /opt/moto/bin/moto_server /usr/local/bin/moto_server \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -m -s /bin/bash agent
CMD ["sleep", "infinity"]
"#;

const TLS_PORT: u16 = 18443;
const MOTO_PORT: &str = "15000";

/// The values the vault holds. Fake.
const GH_FAKE: &str = "gh-fake-token-of-the-tutorial";
const AWS_ID_FAKE: &str = "KHFAKEACCESSKEY00001";
const AWS_KEY_FAKE: &str = "aws-fake-secret-key-of-the-tutorial";
const GCP_FAKE: &str = "gcp-fake-access-token-of-the-tutorial";

/// Values the server's own environment holds, outside the vault. Fake.
const INHERITED_GH: &str = "gh-fake-token-from-the-environment";
const INHERITED_AWS: &str = "aws-fake-secret-from-the-environment";

/// The machine's own logins, made by the person outside Keyholder. Fake.
const MACHINE_GH: &str = "gh-fake-token-of-the-machine-login";
const MACHINE_AWS: &str = "aws-fake-secret-of-the-machine-login";

fn setup(t: &mut Ctx) -> Result<()> {
    t.tls_echo_server(TLS_PORT)?;
    t.spawn(&Cmd::new("moto_server", &["-p", MOTO_PORT]), "moto.log")?;
    t.wait_for("the AWS emulator", "moto.log", |ctx| {
        ctx.run(&Cmd::new(
            "curl",
            &["-s", "-o", "/dev/null", "http://127.0.0.1:15000/"],
        ))
        .is_ok_and(|done| done.code == 0)
    })?;
    let put = |t: &Ctx, path: &str, pairs: &[String]| {
        let mut args = vec![
            "kv".to_owned(),
            "put".to_owned(),
            "-mount=secret".to_owned(),
            path.to_owned(),
        ];
        args.extend(pairs.iter().cloned());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        t.quiet(&t.admin(&args))
    };
    put(t, "my-project/github", &[format!("TOKEN={GH_FAKE}")])?;
    put(
        t,
        "my-project/aws",
        &[
            format!("ACCESS_KEY_ID={AWS_ID_FAKE}"),
            format!("SECRET_ACCESS_KEY={AWS_KEY_FAKE}"),
        ],
    )?;
    put(t, "my-project/gcp", &[format!("ACCESS_TOKEN={GCP_FAKE}")])?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    Ok(())
}

const GH_ENV: &str = r#""env":{"GH_ENTERPRISE_TOKEN":"{{vault://my-project/github/TOKEN}}"}"#;
const AWS_ENV: &str = r#""env":{"AWS_ACCESS_KEY_ID":"{{vault://my-project/aws/ACCESS_KEY_ID}}","AWS_SECRET_ACCESS_KEY":"{{vault://my-project/aws/SECRET_ACCESS_KEY}}"}"#;
const GCP_FILES: &str =
    r#""files":{"CLOUDSDK_AUTH_ACCESS_TOKEN_FILE":"{{vault://my-project/gcp/ACCESS_TOKEN}}"}"#;

fn run(command: &str, args: &str, extra: &str) -> String {
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!(",{extra}")
    };
    format!(r#"{{"command":"{command}","args":{args}{extra}}}"#)
}

fn gh(t: &mut Ctx) -> Result<()> {
    t.step("gh with a token from the vault, and the commands that print it")?;
    t.note("For github.com the variable is GH_TOKEN; for a GitHub Enterprise host, as here, GH_ENTERPRISE_TOKEN.")?;
    let calls = [
        run("gh", r#"["api","/user"]"#, GH_ENV),
        run("gh", r#"["auth","token"]"#, GH_ENV),
        run("gh", r#"["auth","status","--show-token"]"#, GH_ENV),
    ];
    let mut argv = Vec::new();
    for call in &calls {
        argv.push("keyholder_run");
        argv.push(call.as_str());
    }
    t.session("my-project-read", "1h", &argv)?;
    let saw = t.server_saw(&format!("token {GH_FAKE}"));
    t.note(&format!("Did the GitHub API receive the token? {saw}"))
}

fn aws(t: &mut Ctx) -> Result<()> {
    t.step("The AWS CLI with keys from the vault, and the commands that print them")?;
    let calls = [
        run("aws", r#"["sts","get-caller-identity"]"#, AWS_ENV),
        run(
            "aws",
            r#"["configure","export-credentials","--format","env"]"#,
            AWS_ENV,
        ),
        run("aws", r#"["configure","list"]"#, AWS_ENV),
    ];
    let mut argv = Vec::new();
    for call in &calls {
        argv.push("keyholder_run");
        argv.push(call.as_str());
    }
    t.session("my-project-read", "1h", &argv)
}

fn gcloud(t: &mut Ctx) -> Result<()> {
    t.step("gcloud with an access token from the vault, and the command that prints it")?;
    let calls = [
        run("gcloud", r#"["projects","list"]"#, GCP_FILES),
        run("gcloud", r#"["auth","print-access-token"]"#, GCP_FILES),
    ];
    let mut argv = Vec::new();
    for call in &calls {
        argv.push("keyholder_run");
        argv.push(call.as_str());
    }
    t.session("my-project-read", "1h", &argv)?;
    let saw = t.server_saw(&format!("Bearer {GCP_FAKE}"));
    t.note(&format!("Did the Google API receive the token? {saw}"))
}

fn inherited(t: &mut Ctx) -> Result<()> {
    t.step("Credentials that reach a command without a reference")?;
    t.note("1. The MCP client started keyholder-mcp with GH_ENTERPRISE_TOKEN and AWS keys in its environment, as a client configuration can. Keyholder does not pass these variables on: a run gets them only from its request.")?;
    let calls = [
        run("gh", r#"["auth","token"]"#, ""),
        run(
            "aws",
            r#"["configure","export-credentials","--format","env"]"#,
            "",
        ),
    ];
    t.session_with(
        &["my-project-read"],
        "1h",
        &[
            ("GH_ENTERPRISE_TOKEN", INHERITED_GH),
            ("AWS_ACCESS_KEY_ID", "KHFAKEINHERITEDKEY01"),
            ("AWS_SECRET_ACCESS_KEY", INHERITED_AWS),
        ],
        &interleave(&calls),
    )?;

    // The person logged in to gh and the AWS CLI on this machine, outside
    // Keyholder, before the agent started.
    t.quiet(
        &Cmd::new(
            "gh",
            &["auth", "login", "--with-token", "--insecure-storage"],
        )
        .stdin(MACHINE_GH),
    )?;
    t.quiet(&Cmd::new(
        "aws",
        &["configure", "set", "aws_secret_access_key", MACHINE_AWS],
    ))?;
    t.note("2. The person logged in to gh and to the AWS CLI on this machine, outside Keyholder. Those values are not in the vault: Keyholder does not know them, and a command that prints them shows them.")?;
    let calls = [
        run("gh", r#"["auth","token"]"#, ""),
        run("aws", r#"["configure","get","aws_secret_access_key"]"#, ""),
    ];
    t.session("my-project-read", "1h", &interleave(&calls))?;
    t.note("3. The same, with the MCP server given configuration directories of its own (GH_CONFIG_DIR, AWS_SHARED_CREDENTIALS_FILE, AWS_CONFIG_FILE, CLOUDSDK_CONFIG in the client's configuration): the commands it runs do not see the machine's logins.")?;
    t.session_with(
        &["my-project-read"],
        "1h",
        &[
            ("GH_CONFIG_DIR", "/tmp/keyholder-config/gh"),
            (
                "AWS_SHARED_CREDENTIALS_FILE",
                "/tmp/keyholder-config/aws/credentials",
            ),
            ("AWS_CONFIG_FILE", "/tmp/keyholder-config/aws/config"),
            ("CLOUDSDK_CONFIG", "/tmp/keyholder-config/gcloud"),
        ],
        &interleave(&calls),
    )
}

/// keyholder_run and its arguments, for each call.
fn interleave(calls: &[String]) -> Vec<&str> {
    calls
        .iter()
        .flat_map(|call| ["keyholder_run", call.as_str()])
        .collect()
}

fn saved(t: &mut Ctx) -> Result<()> {
    t.step("A command saves a value from the vault, and a later run prints it")?;
    t.note("gh auth login keeps the token in gh's configuration; aws configure set keeps the key in ~/.aws/credentials. A later run reads them back without naming a reference, and still sees a label: Keyholder remembers every value its runs resolved, and reads the project's stored values when the session starts.")?;
    let calls = [
        run(
            "gh",
            r#"["auth","login","--with-token","--insecure-storage"]"#,
            r#""stdin":"{{vault://my-project/github/TOKEN}}""#,
        ),
        run(
            "aws",
            r#"["configure","set","aws_secret_access_key","{{vault://my-project/aws/SECRET_ACCESS_KEY}}"]"#,
            "",
        ),
        run("gh", r#"["auth","token"]"#, ""),
        run("aws", r#"["configure","get","aws_secret_access_key"]"#, ""),
    ];
    let mut argv = Vec::new();
    for call in &calls {
        argv.push("keyholder_run");
        argv.push(call.as_str());
    }
    t.session("my-project-read", "1h", &argv)?;
    t.note("A new session, as after the client restarts:")?;
    let later = [
        run("gh", r#"["auth","token"]"#, ""),
        run("aws", r#"["configure","get","aws_secret_access_key"]"#, ""),
    ];
    let mut argv = Vec::new();
    for call in &later {
        argv.push("keyholder_run");
        argv.push(call.as_str());
    }
    t.session("my-project-read", "1h", &argv)
}
