//! Providers: secrets that live outside the vault. The human already keeps
//! passwords in a password manager; one line of configuration names the
//! command that prints an entry, and the agent uses the entries by
//! reference, with no vault at all.
//!
//! The password manager here is the real `pass` (the standard Unix password
//! store, on top of GnuPG), in a container built from the Dockerfile below.
//! The same line works for any store with a command-line tool: 1Password,
//! Bitwarden, KeePassXC, the macOS Keychain, a cloud secret manager.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial, quote};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "providers",
    about: "a password manager as the store: pass entries used by reference, with no vault",
    needs: &["pass", "gpg", "curl"],
    env: &[
        ("KEYHOLDER_ALLOW", "curl"),
        ("KEYHOLDER_PROVIDER_PASS", PROVIDER),
    ],
    image: Some(DOCKERFILE),
    // No vault: every reference of this tutorial is an entry of the
    // password manager.
    dev_vault: false,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-entry",
            run: entry,
        },
        Case {
            id: "02-field",
            run: field,
        },
        Case {
            id: "03-missing",
            run: missing,
        },
    ],
};

/// The command that prints one entry: `{key}` is the entry's name.
const PROVIDER: &str = r#"["pass","show","{key}"]"#;

/// The machine of the tutorial: the user `agent` with a GnuPG key and a
/// password store that already holds two entries, as a person's would.
const DOCKERFILE: &str = r#"FROM ubuntu:24.04
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends pass gnupg curl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -m -s /bin/bash agent
USER agent
RUN gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key 'Tutorial <agent@example.test>' default default never \
 && pass init agent@example.test \
 && printf 'pw-fake-api-from-pass\nurl: http://127.0.0.1:18080/\n' | pass insert --multiline work/api \
 && printf '{"username":"ana","password":"pw-fake-db-from-pass"}\n' | pass insert --multiline db/main
CMD ["sleep", "infinity"]
"#;

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()
}

/// One khcall session, shown with the line that defines the provider.
fn session(t: &mut Ctx, calls: &[&str]) -> Result<()> {
    t.show_as(
        &format!(
            "KEYHOLDER_PROVIDER_PASS='{PROVIDER}' khcall {}",
            quote(calls)
        ),
        &Cmd::new("khcall", calls),
    )
}

fn entry(t: &mut Ctx) -> Result<()> {
    t.step(
        "The human's password manager already has the secret; the agent uses the entry by name",
    )?;
    t.show(&["pass", "ls"])?;
    t.note("One variable in the MCP client's configuration names the command that prints an entry. No vault is running.")?;
    session(
        t,
        &[
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{ext://pass/work/api#1}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    let saw = t.server_saw("Bearer pw-fake-api-from-pass");
    t.note(&format!(
        "Did the API receive the first line of the entry work/api? {saw}"
    ))
}

fn field(t: &mut Ctx) -> Result<()> {
    t.step("An entry that is a JSON object: #field picks one field")?;
    session(
        t,
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-u","{{ext://pass/db/main#username}}:{{ext://pass/db/main#password}}","http://127.0.0.1:18080/"]}"#,
        ],
    )?;
    t.note("The user name and the password come from the same entry, and both are masked, in base64 too.")
}

fn missing(t: &mut Ctx) -> Result<()> {
    t.step(
        "An entry or a provider that does not exist: a clear refusal, and nothing the tool printed",
    )?;
    session(
        t,
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","X-Pass: {{ext://pass/work/no-such-entry}}","http://127.0.0.1:18080/"]}"#,
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","X-Pass: {{ext://onepassword/work/api}}","http://127.0.0.1:18080/"]}"#,
            "keyholder_run",
            r#"{"command":"curl","args":["-sS","-H","X-Pass: {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#,
        ],
    )
}
