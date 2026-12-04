//! Logins: the passwords and keys programs ask for.
//!
//! ssh, sudo, su and git do not take a password as an argument. This
//! tutorial hands each of them its credential the way it wants it, from the
//! vault, against the real programs: an SSH server with password and key
//! logins, sudo and su with real accounts, a git repository over SSH, and an
//! API with HTTP Basic authentication.
//!
//! It needs accounts with passwords and an SSH server, so it runs in a
//! container built from the Dockerfile below. Every password is fake.

use std::net::TcpStream;

use base64::Engine as _;

use crate::harness::{Case, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "logins",
    about: "ssh by password and by key, sudo, su, git over SSH, HTTP Basic: each asked its own way",
    needs: &["ssh", "sudo", "su", "git", "curl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "ssh,sudo,su,git,curl"),
    ],
    image: Some(DOCKERFILE),
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-ssh-password",
            run: ssh_password,
        },
        Case {
            id: "02-ssh-key",
            run: ssh_key,
        },
        Case {
            id: "03-sudo",
            run: sudo,
        },
        Case {
            id: "04-su",
            run: su,
        },
        Case {
            id: "05-git",
            run: git,
        },
        Case {
            id: "06-http-basic",
            run: http_basic,
        },
        Case {
            id: "07-terminal",
            run: terminal,
        },
    ],
};

/// The machine of the tutorial: the user `agent`, who runs Keyholder and
/// may use sudo with a password; the user `deploy`, reached over SSH with a
/// password or with one of two keys (one of them locked by a passphrase);
/// and a git repository in deploy's home.
const DOCKERFILE: &str = r#"FROM ubuntu:24.04
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      openssh-server openssh-client sudo git curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*
RUN useradd -m -s /bin/bash agent && useradd -m -s /bin/bash deploy \
 && echo 'agent:pw-fake-agent-login' | chpasswd \
 && echo 'deploy:pw-fake-deploy-login' | chpasswd \
 && echo 'agent ALL=(ALL) ALL' > /etc/sudoers.d/agent && chmod 0440 /etc/sudoers.d/agent \
 && mkdir -p /run/sshd && ssh-keygen -A \
 && printf 'Port 2222\nListenAddress 127.0.0.1\nPasswordAuthentication yes\nPubkeyAuthentication yes\nUsePAM no\nPermitRootLogin no\n' > /etc/ssh/sshd_config.d/kh.conf \
 && install -d -o agent -g agent -m 700 /home/agent/.ssh /kh-keys \
 && printf '[127.0.0.1]:2222 %s\n' "$(cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub)" > /home/agent/.ssh/known_hosts \
 && ssh-keygen -q -t ed25519 -N '' -C deploy-key -f /kh-keys/deploy_key \
 && ssh-keygen -q -t ed25519 -N 'pp-fake-key-passphrase' -C deploy-key-locked -f /kh-keys/deploy_key_locked \
 && chown agent:agent /home/agent/.ssh/known_hosts /kh-keys/* \
 && install -d -o deploy -g deploy -m 700 /home/deploy/.ssh \
 && cat /kh-keys/deploy_key.pub /kh-keys/deploy_key_locked.pub > /home/deploy/.ssh/authorized_keys \
 && chown deploy:deploy /home/deploy/.ssh/authorized_keys && chmod 600 /home/deploy/.ssh/authorized_keys
USER deploy
RUN git init -q --bare -b main /home/deploy/project.git \
 && git init -q -b main /tmp/seed && cd /tmp/seed \
 && GIT_AUTHOR_NAME=deploy GIT_AUTHOR_EMAIL=deploy@example.test GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' \
    GIT_COMMITTER_NAME=deploy GIT_COMMITTER_EMAIL=deploy@example.test GIT_COMMITTER_DATE='2026-01-01T00:00:00Z' \
    git commit -q --allow-empty -m 'first commit' \
 && git push -q /home/deploy/project.git main && rm -rf /tmp/seed
USER root
CMD ["/usr/sbin/sshd", "-D", "-e"]
"#;

const SSH_PORT: u16 = 2222;
const API_PASSWORD: &str = "pw-fake-api-password";

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    t.wait_for("the SSH server", "bao.log", |_| {
        TcpStream::connect(("127.0.0.1", SSH_PORT)).is_ok()
    })?;
    t.quiet(&t.admin(&[
        "policy",
        "write",
        "my-project-read",
        "deploy/policy-project-read.hcl",
    ]))?;
    Ok(())
}

fn ssh_password(t: &mut Ctx) -> Result<()> {
    t.step("ssh asks for a password: the answer comes from the vault, through askpass")?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/ssh",
        "PASSWORD=pw-fake-deploy-login",
        "PRIVATE_KEY=@/kh-keys/deploy_key",
        "LOCKED_KEY=@/kh-keys/deploy_key_locked",
        "PASSPHRASE=pp-fake-key-passphrase",
    ])?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"ssh","args":["-p","2222","deploy@127.0.0.1","whoami"],"askpass":"{{vault://my-project/ssh/PASSWORD}}"}"#,
        ],
    )
}

fn ssh_key(t: &mut Ctx) -> Result<()> {
    t.step("A private key from the vault, in an ssh-agent that lives for one run")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"ssh","args":["-p","2222","-o","BatchMode=yes","deploy@127.0.0.1","whoami"],"ssh_keys":["{{vault://my-project/ssh/PRIVATE_KEY}}"]}"#,
            "keyholder_run",
            r#"{"command":"ssh","args":["-p","2222","-o","BatchMode=yes","deploy@127.0.0.1","whoami"]}"#,
        ],
    )?;
    t.note("The second call has no ssh_keys: the key was never a file and the agent ended with the first run, so nothing is left to log in with.")?;
    t.note(
        "A key locked by a passphrase: the key goes in ssh_keys and its passphrase in askpass.",
    )?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"ssh","args":["-p","2222","-o","BatchMode=yes","deploy@127.0.0.1","whoami"],"ssh_keys":["{{vault://my-project/ssh/LOCKED_KEY}}"],"askpass":"{{vault://my-project/ssh/PASSPHRASE}}"}"#,
        ],
    )
}

fn sudo(t: &mut Ctx) -> Result<()> {
    t.step("sudo: the password through askpass (-A) or on standard input (-S)")?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/sudo",
        "PASSWORD=pw-fake-agent-login",
    ])?;
    // -k: never use a password sudo remembers from an earlier call.
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"sudo","args":["-k","-A","id","-u"],"askpass":"{{vault://my-project/sudo/PASSWORD}}"}"#,
            "keyholder_run",
            r#"{"command":"sudo","args":["-k","-S","-p","","id","-u"],"stdin":"{{vault://my-project/sudo/PASSWORD}}\n"}"#,
        ],
    )
}

fn su(t: &mut Ctx) -> Result<()> {
    t.step("su reads the password from standard input")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"su","args":["deploy","-c","whoami"],"stdin":"{{vault://my-project/ssh/PASSWORD}}\n"}"#,
        ],
    )
}

fn git(t: &mut Ctx) -> Result<()> {
    t.step("git over SSH: the same askpass answer reaches the ssh that git starts")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"git","args":["ls-remote","ssh://deploy@127.0.0.1:2222/home/deploy/project.git"],"askpass":"{{vault://my-project/ssh/PASSWORD}}"}"#,
        ],
    )
}

fn http_basic(t: &mut Ctx) -> Result<()> {
    t.step(
        "HTTP Basic: the API reflects the header, and the base64 of the password is masked too",
    )?;
    t.show_admin(&[
        "kv",
        "put",
        "-mount=secret",
        "my-project/api",
        &format!("PASSWORD={API_PASSWORD}"),
    ])?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-u","ci-bot:{{vault://my-project/api/PASSWORD}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    let pair = base64::engine::general_purpose::STANDARD.encode(format!("ci-bot:{API_PASSWORD}"));
    let saw = t.server_saw(&format!("Basic {pair}"));
    t.note(&format!(
        "Did the API receive the user and the stored password? {saw}"
    ))?;
    t.note("curl sends the pair as base64. The agent reads back the label where the password's part of the base64 was; what stays in front of it is the user name.")
}

fn terminal(t: &mut Ctx) -> Result<()> {
    t.step("A program that asks only on its terminal: the answer is typed when it asks")?;
    t.note("Without askpass, ssh asks for the password on the terminal it runs in. With prompts the command gets a terminal of its own, and the answer is typed there when the question appears.")?;
    t.session(
        "my-project-read",
        "1h",
        &[
            "keyholder_run",
            r#"{"command":"ssh","args":["-p","2222","-o","NumberOfPasswordPrompts=1","deploy@127.0.0.1","whoami"],"prompts":[{"prompt":"password:","answer":"{{vault://my-project/ssh/PASSWORD}}"}]}"#,
        ],
    )?;
    t.note("The question is in the output; what was typed is not, because ssh had turned the terminal's echo off before reading. On a terminal stdout and stderr are one stream, returned as stdout.")
}
