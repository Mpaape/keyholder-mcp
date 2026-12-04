//! Persistent vault. OpenBao from deploy/server.hcl, with data on disk and
//! TLS: initialize, unseal, set up without the root token, use it from
//! Keyholder over TLS, restart (sealed again), unseal, back up.

use base64::Engine as _;
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial, VAULT_PORT};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "server",
    about: "init and unseal, setup without the root token, TLS, restart, backup",
    needs: &["curl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl"),
    ],
    // The dev server is not used here: each case drives the real server.
    image: None,
    dev_vault: false,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-init",
            run: init,
        },
        Case {
            id: "02-setup",
            run: set_up,
        },
        Case {
            id: "03-tls",
            run: tls,
        },
        Case {
            id: "04-restart",
            run: restart,
        },
        Case {
            id: "05-backup",
            run: backup,
        },
    ],
};

const CALL_API: &str = r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#;
const SERVER_LOG: &str = "bao.log";

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    let tls = t.work().join("tls");
    std::fs::create_dir_all(&tls)?;
    std::fs::create_dir_all(t.work().join("data"))?;

    // A local certificate authority and a certificate for 127.0.0.1. With a
    // company CA, only BAO_CACERT changes.
    let ca_key = KeyPair::generate()?;
    let mut ca = CertificateParams::new(Vec::<String>::new())?;
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    ca.distinguished_name
        .push(DnType::CommonName, "keyholder-tutorial-ca");
    let ca_cert = ca.self_signed(&ca_key)?;
    let server_key = KeyPair::generate()?;
    let mut server = CertificateParams::new(vec!["127.0.0.1".to_owned(), "localhost".to_owned()])?;
    server
        .distinguished_name
        .push(DnType::CommonName, "127.0.0.1");
    let server_cert = server.signed_by(&server_key, &Issuer::from_params(&ca, &ca_key))?;
    std::fs::write(tls.join("ca.pem"), ca_cert.pem())?;
    std::fs::write(tls.join("tls.pem"), server_cert.pem())?;
    std::fs::write(tls.join("tls.key"), server_key.serialize_pem())?;

    // deploy/server.hcl itself, with the paths and ports moved into the work
    // directory.
    let work = t.work().display().to_string();
    let config = std::fs::read_to_string(t.root.join("deploy/server.hcl"))?
        .replace("/var/lib/openbao/data", &format!("{work}/data"))
        .replace("/etc/openbao/tls", &format!("{work}/tls"))
        .replace("127.0.0.1:8200", &format!("127.0.0.1:{VAULT_PORT}"))
        .replace("127.0.0.1:8201", &format!("127.0.0.1:{}", VAULT_PORT + 1));
    std::fs::write(t.work().join("server.hcl"), config)?;

    t.set_env("BAO_ADDR", format!("https://127.0.0.1:{VAULT_PORT}"));
    t.set_env("BAO_CACERT", tls.join("ca.pem"));
    Ok(())
}

/// Runs `bao server -config` like a service would. Returns the handle that
/// stops it.
fn server_start(t: &mut Ctx) -> Result<usize> {
    let config = format!("-config={}", t.work().join("server.hcl").display());
    let handle = t.spawn(&Cmd::new("bao", &["server", &config]), SERVER_LOG)?;
    // `bao status` exits 0 unsealed and 2 sealed; 1 is "not answering yet".
    t.wait_for("OpenBao", SERVER_LOG, |ctx| {
        ctx.run(&Cmd::new("bao", &["status"]))
            .is_ok_and(|done| done.code != 1)
    })?;
    Ok(handle)
}

/// Initialized and sealed, read from `bao status -format=json`.
fn state(t: &Ctx) -> String {
    let status = t
        .run(&Cmd::new("bao", &["status", "-format=json"]))
        .ok()
        .and_then(|done| serde_json::from_str::<serde_json::Value>(&done.stdout).ok())
        .unwrap_or_default();
    format!(
        "initialized={} sealed={} unseal_progress={}/{}",
        status["initialized"], status["sealed"], status["progress"], status["t"]
    )
}

fn init_file(t: &Ctx) -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&std::fs::read(
        t.work().join("init.json"),
    )?)?)
}

/// Unseals with the given keys of the init output (1-based), then waits
/// until the node is the active one and answers requests.
fn unseal(t: &mut Ctx, keys: &[usize]) -> Result<()> {
    let init = init_file(t)?;
    for n in keys {
        let key = init["unseal_keys_b64"][n - 1]
            .as_str()
            .ok_or("the init output has no such unseal key")?
            .to_owned();
        // The command prints keys; its output never goes to the records.
        t.show_as(
            &format!("bao operator unseal <unseal key {n}> >/dev/null"),
            &Cmd::new("bao", &["operator", "unseal", &key]).discard_stdout(),
        )?;
        let now = state(t);
        t.note(&format!("Vault: {now}"))?;
    }
    t.wait_for("the active node", SERVER_LOG, |ctx| {
        ctx.run(&Cmd::new("bao", &["read", "-format=json", "sys/leader"]))
            .is_ok_and(|done| done.stdout.contains("\"is_self\": true"))
    })
}

fn init(t: &mut Ctx) -> Result<()> {
    t.step("Start the server, initialize it once, unseal it with 2 of 3 keys")?;
    t.service = Some(server_start(t)?);
    t.show(&["bao", "status"])?;
    let init_json = t.work().join("init.json");
    t.show_as(
        "bao operator init -key-shares=3 -key-threshold=2 -format=json > <file kept offline>",
        &Cmd::new(
            "bao",
            &[
                "operator",
                "init",
                "-key-shares=3",
                "-key-threshold=2",
                "-format=json",
            ],
        )
        .stdout_to(&init_json),
    )?;
    t.note("The file now holds 3 unseal keys and the root token. It never goes into a repository; give each key to a different place or person.")?;
    unseal(t, &[1, 2])
}

fn set_up(t: &mut Ctx) -> Result<()> {
    t.step("With the root token: KV, policies and an administrator login; then the root token is revoked")?;
    t.root_token = init_file(t)?["root_token"]
        .as_str()
        .ok_or("the init output has no root token")?
        .to_owned();
    t.show_admin(&["secrets", "enable", "-path=secret", "kv-v2"])?;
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
    t.show_admin(&[
        "policy",
        "write",
        "keyholder-admin",
        "deploy/policy-admin.hcl",
    ])?;
    t.show_admin(&["auth", "enable", "userpass"])?;

    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|e| format!("random password: {e}"))?;
    let password = base64::engine::general_purpose::STANDARD.encode(random);
    let user = [
        "write",
        "auth/userpass/users/admin",
        "password=<password>",
        "token_policies=keyholder-admin",
        "token_ttl=8h",
        "token_max_ttl=8h",
    ];
    let mut with_password = user;
    let password_arg = format!("password={password}");
    with_password[2] = &password_arg;
    let create = t.admin(&with_password);
    t.show_as(&format!("bao {}", user.join(" ")), &create)?;
    t.show_admin(&["token", "revoke", "-self"])?;
    t.note("The root token no longer exists. Each day the administrator logs in instead:")?;

    let token_file = t.work().join("admin.token");
    t.show_as(
        "bao login -method=userpass -field=token username=admin password=<password> > <administrator token>",
        &Cmd::new(
            "bao",
            &[
                "login",
                "-method=userpass",
                "-field=token",
                "username=admin",
                &password_arg,
            ],
        )
        // bao login keeps a copy of the token in the home directory.
        .env("HOME", t.work())
        .stdout_to(&token_file),
    )?;
    // From here on, admin is the administrator.
    t.root_token = std::fs::read_to_string(&token_file)?
        .trim_end_matches('\n')
        .to_owned();
    let lookup: serde_json::Value =
        serde_json::from_str(&t.quiet(&t.admin(&["token", "lookup", "-format=json"]))?)?;
    let policies: Vec<&str> = lookup["data"]["policies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .collect();
    t.note(&format!(
        "Policies of the administrator's token: {}",
        policies.join(", ")
    ))
}

fn tls(t: &mut Ctx) -> Result<()> {
    t.step("Keyholder reaches the vault over TLS; without the CA it refuses to connect")?;
    t.session(
        "my-project-read",
        "1h",
        &["keyholder_status", "keyholder_run", CALL_API],
    )?;
    let saw = t.server_saw("Bearer tok-fake-not-a-real-secret");
    t.note(&format!("Did the API receive the stored token? {saw}"))?;
    let wrapped = t.wrapped_token("my-project-read", "1h")?;
    t.show_as(
        "BAO_CACERT= BAO_WRAPPING_TOKEN=<wrapped token> khcall keyholder_status",
        &Ctx::khcall(&wrapped, &["keyholder_status"]).env_remove("BAO_CACERT"),
    )
}

fn restart(t: &mut Ctx) -> Result<()> {
    t.step("After a restart the vault is sealed: Keyholder fails cleanly, then works once it is unsealed")?;
    let wrapped = t.wrapped_token("my-project-read", "1h")?;
    t.note("A wrapped token was issued before the restart.")?;
    let old = t
        .service
        .ok_or("the server of the first case is not running")?;
    t.stop(old);
    t.service = Some(server_start(t)?);
    let now = state(t);
    t.note(&format!("Vault after the restart: {now}"))?;
    t.show_as(
        "BAO_WRAPPING_TOKEN=<same wrapped token> khcall keyholder_status",
        &Ctx::khcall(&wrapped, &["keyholder_status"]),
    )?;
    unseal(t, &[2, 3])?;
    t.show_as(
        "BAO_WRAPPING_TOKEN=<same wrapped token> khcall keyholder_list",
        &Ctx::khcall(&wrapped, &["keyholder_list"]),
    )
}

fn backup(t: &mut Ctx) -> Result<()> {
    t.step("A snapshot of the whole vault, taken by the administrator")?;
    let snapshot = t.work().join("backup.snap");
    let save = t.admin(&[
        "operator",
        "raft",
        "snapshot",
        "save",
        &snapshot.display().to_string(),
    ]);
    t.show_as("bao operator raft snapshot save <backup file>", &save)?;
    let written = std::fs::metadata(&snapshot).is_ok_and(|meta| meta.len() > 0);
    t.note(&format!(
        "Snapshot written: {}. It is encrypted with the vault's keys; it is restored with `bao operator raft snapshot restore` and unsealed with the same keys.",
        if written { "yes" } else { "no" }
    ))
}
