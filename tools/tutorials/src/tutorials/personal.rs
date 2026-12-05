//! The personal vault: one command makes a vault on the machine, another
//! keeps an API key in it, and the agent uses the key with no vault
//! settings at all. Then the machine "restarts": the vault stops, and the
//! next call of the agent starts it and unseals it without asking anything.
//!
//! `KEYHOLDER_HOME` points at the run's own directory, so nothing here
//! touches the vault of the person running the tutorial, and `--no-client`
//! keeps `setup` from registering the server in their Claude Code.

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial, quote};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "personal",
    about: "a personal vault in one command: keep API keys, the agent uses them, a restart asks nothing",
    needs: &["bao", "curl", "pkill"],
    env: &[],
    image: None,
    dev_vault: false,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-setup",
            run: create,
        },
        Case {
            id: "02-keep",
            run: keep,
        },
        Case {
            id: "03-agent",
            run: agent,
        },
        Case {
            id: "04-restart",
            run: restart,
        },
    ],
};

const OPENAI: &str = "sk-fake-openai-not-a-real-key";
const STRIPE: &str = "sk_test_fake_stripe_not_real";

/// Stops the vault of this run, or one a run cut short left behind.
fn stop_vault(t: &Ctx) {
    let _ = t.run(&Cmd::new(
        "pkill",
        &["-f", "kh-tutorial-.*/keyholder-home/bao.hcl"],
    ));
}

fn setup(t: &mut Ctx) -> Result<()> {
    stop_vault(t);
    // No vault configured: what a person has after installing Keyholder.
    t.unset_env("BAO_ADDR");
    let home = t.work().join("keyholder-home");
    t.set_env("KEYHOLDER_HOME", &home);
    // The `bao` the tutorials run goes where `setup` would download the
    // pinned release, so the run neither downloads nor depends on the network.
    let bao = std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join("bao"))
                .find(|p| p.is_file())
        })
        .ok_or("no bao on the PATH")?;
    let dest = home.join("bin").join(PINNED).join("bao");
    std::fs::create_dir_all(dest.parent().unwrap_or(&home))?;
    std::fs::copy(&bao, &dest)?;
    t.echo_server()
}

/// The OpenBao the personal vault pins; CI's tutorials run the same one.
const PINNED: &str = "2.7.3";

fn create(t: &mut Ctx) -> Result<()> {
    t.step("One command makes the vault")?;
    t.note(
        "`setup` installs the OpenBao version Keyholder pins (downloaded and checked against the checksums written in Keyholder; here it is already in place), starts it with its data in Keyholder's directory, initializes it with one unseal key, makes a token that only manages the `me` project, and revokes the root token. Without `--no-client` it also registers the server in Claude Code and Codex when they are installed.",
    )?;
    t.show(&["keyholder-mcp", "setup", "--no-client"])?;
    let mode = file_mode(&t.work().join("keyholder-home/keyholder.json"));
    t.note(&format!(
        "keyholder.json, which holds the unseal key and that token, has mode {mode}: only its owner reads it."
    ))
}

#[cfg(unix)]
fn file_mode(path: &std::path::Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).map_or_else(
        |_| "missing".to_owned(),
        |m| format!("{:o}", m.permissions().mode() & 0o777),
    )
}

#[cfg(not(unix))]
fn file_mode(_: &std::path::Path) -> String {
    "n/a".to_owned()
}

fn keep(t: &mut Ctx) -> Result<()> {
    t.step("Keep API keys")?;
    t.note(
        "The value is asked without echo, or read from a pipe as here; it is never an argument, which would stay in the shell's history. A name alone goes to the `keys` group; `work/STRIPE_KEY` goes to `work`.",
    )?;
    let set = |name: &str, value: &str| Cmd::new("keyholder-mcp", &["set", name]).stdin(value);
    t.show_as(
        "keyholder-mcp set OPENAI_API_KEY      # the value is typed, not shown",
        &set("OPENAI_API_KEY", OPENAI),
    )?;
    t.show_as(
        "keyholder-mcp set work/STRIPE_KEY     # the value is typed, not shown",
        &set("work/STRIPE_KEY", STRIPE),
    )?;
    t.show(&["keyholder-mcp", "ls"])
}

/// The agent's client: khcall starts the server with no vault settings.
fn agent_call(t: &mut Ctx, calls: &[&str]) -> Result<()> {
    t.show_as(
        &format!("khcall {}", quote(calls)),
        &Cmd::new("khcall", calls),
    )
}

fn agent(t: &mut Ctx) -> Result<()> {
    t.step("The agent uses them, with no vault settings")?;
    t.note(
        "khcall plays the agent's client and starts `keyholder-mcp` with no BAO_ADDR and no token: the server finds the personal vault, makes itself a token that only reads `me`, and allows the commands `setup` listed.",
    )?;
    agent_call(
        t,
        &[
            "keyholder_list",
            "keyholder_run",
            r#"{"command":"curl","args":["-s","-H","Authorization: Bearer {{vault://me/keys/OPENAI_API_KEY}}","http://127.0.0.1:18080/v1/models"]}"#,
        ],
    )?;
    let received = t.api_received();
    t.note(&format!(
        "The API received the real key: {}. The agent read only the label.",
        if received == format!("Bearer {OPENAI}") {
            "yes"
        } else {
            "no"
        }
    ))
}

fn restart(t: &mut Ctx) -> Result<()> {
    t.step("After a restart, nothing to do")?;
    t.note(
        "A vault that keeps its data on disk starts sealed. Here it is stopped as a reboot would; the next time the agent's client starts the server, Keyholder starts the vault again and unseals it with the saved key.",
    )?;
    t.show_as(
        "pkill -f keyholder-home/bao.hcl        # the machine restarts",
        &Cmd::new("pkill", &["-f", "kh-tutorial-.*/keyholder-home/bao.hcl"]),
    )?;
    std::thread::sleep(std::time::Duration::from_secs(1));
    agent_call(
        t,
        &[
            "keyholder_run",
            r#"{"command":"curl","args":["-s","-H","Authorization: Bearer {{vault://me/work/STRIPE_KEY}}","http://127.0.0.1:18080/v1/charges"]}"#,
        ],
    )?;
    let received = t.api_received();
    t.note(&format!(
        "The API received the real key: {}.",
        if received == format!("Bearer {STRIPE}") {
            "yes"
        } else {
            "no"
        }
    ))?;
    stop_vault(t);
    Ok(())
}
