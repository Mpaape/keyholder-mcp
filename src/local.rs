//! A personal vault on this machine, run and unlocked by Keyholder itself.
//!
//! ```text
//! keyholder-mcp setup              create the vault, register the MCP server
//! keyholder-mcp set NAME           keep a value (asked without echo, or from a pipe)
//! keyholder-mcp ls                 the references, never the values
//! keyholder-mcp rm NAME            remove a value
//! keyholder-mcp allow [CMD...]     show or extend the commands the agent may run
//! keyholder-mcp allow --remove CMD
//! ```
//!
//! `setup` puts a real OpenBao in a directory of its own (`KEYHOLDER_HOME`,
//! by default `~/.local/share/keyholder`): it downloads the pinned OpenBao
//! release and checks it (see `openbao`), or uses the `bao` that
//! `KEYHOLDER_BAO` names, initializes it with
//! one unseal key, makes an admin token limited to the `me` project, revokes
//! the root token and saves what it needs in `keyholder.json` (mode 0600).
//!
//! When the MCP server, `exec` or the console start with no vault
//! configured (`BAO_ADDR` unset), they use this vault: they start it when
//! it is not running, unseal it when it is sealed (after a reboot), and the
//! server gets a token that only reads the project. Nothing is asked again.
//!
//! When a new Keyholder pins a newer OpenBao, the commands of this module
//! install it and the vault runs it from its next start; `setup` (and
//! `update`) restart a running vault with it at once. A vault never goes
//! back to an older version, and a `bao` of the person's own is never
//! replaced.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::bao::{self, Store};
use crate::error::{Error, Result};
use crate::openbao;
use crate::refs;

/// The project of the personal vault: references are `vault://me/...`.
pub const SCOPE: &str = "me";
/// The group a value goes to when its name has none.
pub const GROUP: &str = "keys";
/// The port tried first; another free one is taken when it is in use.
pub const PORT: u16 = 18200;
const FILE: &str = "keyholder.json";
/// Where the running vault writes its process id, to stop it for an upgrade.
const PID_FILE: &str = "bao.pid";
const MOUNT: &str = "secret";
const ADMIN_POLICY: &str = "keyholder-admin";
/// How long the agent's token lasts; the server makes a new one at each start.
const AGENT_TTL: &str = "168h";
/// How long the vault may take to answer or become active.
const WAIT: Duration = Duration::from_secs(15);
/// How long one probe of a starting vault may take.
const PROBE: Duration = Duration::from_secs(2);
/// How long the admin token lasts: the token method's maximum is raised to it.
const ADMIN_TTL: &str = "87600h";

/// Commands the agent may run from the start: clients of services, no
/// interpreter that could print a value in another form.
pub const DEFAULT_ALLOW: &[&str] = &[
    "curl",
    "wget",
    "http",
    "gh",
    "git",
    "ssh",
    "scp",
    "rsync",
    "aws",
    "gcloud",
    "az",
    "kubectl",
    "helm",
    "docker",
    "psql",
    "mysql",
    "redis-cli",
];

const USAGE: &str = "usage: keyholder-mcp setup [--no-client]
       keyholder-mcp set [GROUP/]NAME      (the value is asked, or read from a pipe)
       keyholder-mcp ls
       keyholder-mcp rm [GROUP/]NAME
       keyholder-mcp allow [CMD...] | allow --remove CMD...";

/// What `setup` saved. The file is the key to the vault: mode 0600.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub addr: String,
    pub bao: PathBuf,
    /// The version of `bao`; empty in files of Keyholder 0.8.0.
    #[serde(default)]
    pub bao_version: String,
    pub unseal_key: String,
    pub admin_token: String,
    pub scope: String,
    pub allow: Vec<String>,
}

/// The vault's directory: `KEYHOLDER_HOME`, or the system's data directory.
pub fn home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("KEYHOLDER_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("keyholder"));
    }
    let home = std::env::var_os("HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support/keyholder"));
    }
    std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join("keyholder"))
        .or_else(|| home.map(|h| h.join(".local/share/keyholder")))
}

/// Whether the server should use the personal vault: no vault configured
/// in the environment, and a vault set up on this machine.
pub fn wanted() -> Option<Saved> {
    let configured = ["BAO_ADDR", "VAULT_ADDR"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()));
    if configured {
        return None;
    }
    load().ok().flatten()
}

/// Reads `keyholder.json`; `None` when the vault was never set up.
pub fn load() -> Result<Option<Saved>> {
    let Some(dir) = home() else { return Ok(None) };
    let path = dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| Error::other(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::other(format!("{}: {e}", path.display()))),
    }
}

fn save(dir: &Path, saved: &Saved) -> Result<()> {
    let path = dir.join(FILE);
    let text = serde_json::to_string_pretty(saved).map_err(|e| Error::other(e.to_string()))?;
    // Written beside it and renamed over it: a crash or a full disk midway
    // never leaves the only copy of the unseal key half written.
    let next = dir.join(format!("{FILE}.new"));
    write_private(&next, text.as_bytes())?;
    std::fs::rename(&next, &path)
        .map_err(|e| Error::other(format!("write {}: {e}", path.display())))
}

/// Writes a file only its owner can read.
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let fail = |e: std::io::Error| Error::other(format!("write {}: {e}", path.display()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(fail)?;
    }
    file.write_all(bytes).map_err(fail)?;
    file.sync_all().map_err(fail)
}

/// The server's configuration file for OpenBao: integrated storage in the
/// directory, HTTP on the loopback only, and the next port for the
/// storage's own cluster traffic.
pub fn server_config(dir: &Path, port: u16) -> String {
    // HCL strings take forward slashes on every system.
    let data = dir.join("data").to_string_lossy().replace('\\', "/");
    let pid = dir.join(PID_FILE).to_string_lossy().replace('\\', "/");
    let cluster = port.saturating_add(1);
    format!(
        "# Written by keyholder-mcp setup.\n\
         storage \"raft\" {{\n  path    = \"{data}\"\n  node_id = \"keyholder\"\n}}\n\
         listener \"tcp\" {{\n  address         = \"127.0.0.1:{port}\"\n  cluster_address = \"127.0.0.1:{cluster}\"\n  tls_disable     = true\n}}\n\
         api_addr      = \"http://127.0.0.1:{port}\"\n\
         cluster_addr  = \"https://127.0.0.1:{cluster}\"\n\
         disable_mlock = true\n\
         ui            = true\n\
         pid_file      = \"{pid}\"\n"
    )
}

fn admin_policy(scope: &str) -> String {
    format!(
        "# Written by keyholder-mcp setup: the person's own token.\n\
         path \"{MOUNT}/data/{scope}/*\" {{ capabilities = [\"create\", \"read\", \"update\", \"delete\"] }}\n\
         path \"{MOUNT}/metadata/{scope}\" {{ capabilities = [\"list\"] }}\n\
         path \"{MOUNT}/metadata/{scope}/*\" {{ capabilities = [\"list\", \"read\", \"delete\"] }}\n\
         path \"sys/policies/acl/{scope}-read\" {{ capabilities = [\"create\", \"update\", \"read\"] }}\n\
         path \"auth/token/create-orphan\" {{ capabilities = [\"create\", \"update\", \"sudo\"] }}\n"
    )
}

/// Talks to the vault's HTTP API on the loopback.
struct Api {
    http: reqwest::Client,
    addr: String,
}

impl Api {
    fn new(addr: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| Error::other(format!("HTTP client: {e}")))?;
        Ok(Self {
            http,
            addr: addr.trim_end_matches('/').to_owned(),
        })
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Result<Value> {
        let mut req = self
            .http
            .request(method, format!("{}/v1/{path}", self.addr));
        if let Some(token) = token {
            req = req.header("X-Vault-Token", token);
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::other(format!("cannot reach the vault at {}: {e}", self.addr)))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status >= 400 {
            // The errors of these calls name no value.
            let why = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["errors"].as_array().cloned())
                .map(|errs| {
                    errs.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            return Err(Error::other(format!("{path}: HTTP {status} {why}")));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// `(initialized, sealed)`, or an error when nothing answers within
    /// `PROBE`.
    async fn state(&self) -> Result<(bool, bool)> {
        let st = tokio::time::timeout(PROBE, self.call(Method::GET, "sys/seal-status", None, None))
            .await
            .map_err(|_| Error::other(format!("no answer from {} in time", self.addr)))??;
        Ok((
            st["initialized"].as_bool().unwrap_or(false),
            st["sealed"].as_bool().unwrap_or(true),
        ))
    }

    /// Waits until the unsealed node serves requests: integrated storage
    /// elects itself leader a moment after the unseal.
    async fn wait_active(&self) -> Result<()> {
        let deadline = tokio::time::Instant::now() + WAIT;
        while tokio::time::Instant::now() < deadline {
            let probe = self.http.get(format!("{}/v1/sys/health", self.addr)).send();
            if let Ok(Ok(resp)) = tokio::time::timeout(PROBE, probe).await
                && resp.status().as_u16() == 200
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Err(Error::other(
            "the personal vault did not become active; see bao.log",
        ))
    }

    async fn unseal(&self, key: &str) -> Result<()> {
        let st = self
            .call(Method::PUT, "sys/unseal", None, Some(json!({ "key": key })))
            .await?;
        if st["sealed"].as_bool() == Some(false) {
            Ok(())
        } else {
            Err(Error::other("the vault did not unseal with the saved key"))
        }
    }
}

/// Starts the vault in the background, detached from this process, so it
/// outlives the server and the terminal.
fn spawn(bao: &Path, dir: &Path) -> Result<std::process::Child> {
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("bao.log"))
        .map_err(|e| Error::other(format!("open bao.log: {e}")))?;
    let err = log
        .try_clone()
        .map_err(|e| Error::other(format!("open bao.log: {e}")))?;
    let mut cmd = Command::new(bao);
    cmd.arg("server")
        .arg(format!("-config={}", dir.join("bao.hcl").display()))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err);
    // Only what the vault needs from the environment: none of the person's
    // credentials.
    cmd.env_clear();
    for name in [
        "PATH",
        "HOME",
        "TMPDIR",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
    ] {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and touches no memory of the
        // parent; a new session keeps the vault alive when the client that
        // started the server ends its process group.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(windows)]
    keep_std_handles();
    cmd.spawn()
        .map_err(|e| Error::other(format!("start {}: {e}", bao.display())))
}

/// Windows hands every inheritable handle of the parent to a new process.
/// The vault outlives this process: holding its standard handles (the
/// pipes of the MCP client or of a shell), it would keep them open, and
/// the client would wait for an end that never comes. They stop being
/// inheritable; the commands of a run get their own pipes.
#[cfg(windows)]
fn keep_std_handles() {
    use std::ffi::c_void;
    const STD_HANDLES: [u32; 3] = [-10i32 as u32, -11i32 as u32, -12i32 as u32];
    const HANDLE_FLAG_INHERIT: u32 = 1;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    for which in STD_HANDLES {
        // SAFETY: plain Win32 calls on this process's own standard handles.
        unsafe {
            let handle = GetStdHandle(which);
            if !handle.is_null() && handle as isize != -1 {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

/// Waits until the vault answers, at most `WAIT` in all.
async fn wait_up(api: &Api) -> Result<(bool, bool)> {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        match api.state().await {
            Ok(st) => return Ok(st),
            Err(e) if tokio::time::Instant::now() >= deadline => {
                return Err(e.context("the personal vault did not start; see bao.log"));
            }
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Makes sure the vault runs and is unsealed: starts it, unseals it. With
/// `install`, a missing or outdated OpenBao of Keyholder's is installed
/// first; without it (the MCP server's start, which must be quick) the one
/// already there is used.
pub async fn ensure_running(saved: &Saved, install: bool) -> Result<()> {
    let dir = home().ok_or_else(|| Error::other("no home directory for the personal vault"))?;
    let api = Api::new(&saved.addr)?;
    let (_, sealed) = match api.state().await {
        Ok(st) => st,
        Err(_) => {
            let mut saved = saved.clone();
            binary(&dir, &mut saved, install).await?;
            // Written again at each start: a vault made by an older Keyholder
            // gets the current settings (its pid file).
            let port = port_of(&saved.addr)?;
            std::fs::write(dir.join("bao.hcl"), server_config(&dir, port))
                .map_err(|e| Error::other(format!("write bao.hcl: {e}")))?;
            spawn(&saved.bao, &dir)?;
            wait_up(&api).await?
        }
    };
    if sealed {
        api.unseal(&saved.unseal_key).await?;
    }
    api.wait_active().await
}

/// The port in the vault's address.
fn port_of(addr: &str) -> Result<u16> {
    addr.rsplit(':')
        .next()
        .and_then(|p| p.trim_end_matches('/').parse().ok())
        .ok_or_else(|| Error::other(format!("no port in {addr}")))
}

/// The version of the saved binary, as far as it is known.
fn saved_version(dir: &Path, saved: &Saved) -> String {
    if !saved.bao_version.is_empty() {
        return saved.bao_version.clone();
    }
    if saved.bao == dir.join("bin").join(openbao::EXE) {
        return openbao::FIRST.to_owned();
    }
    openbao::version_of(&saved.bao).unwrap_or_default()
}

/// Picks the binary to start the vault with, and saves the choice when it
/// changes. Keyholder's own OpenBao is replaced by the pinned version when
/// it is older or missing (installed when `install`, or used when already
/// there); a `bao` of the person's own is kept, and a vault whose data a
/// newer version wrote never starts with an older one.
async fn binary(dir: &Path, saved: &mut Saved, install: bool) -> Result<()> {
    let current = saved_version(dir, saved);
    let exists = saved.bao.is_file();
    if exists && (!openbao::managed(dir, &saved.bao) || !openbao::newer(openbao::VERSION, &current))
    {
        return Ok(());
    }
    if !exists && openbao::newer(&current, openbao::VERSION) {
        return Err(Error::other(format!(
            "{} (OpenBao {current}) is gone, and this Keyholder pins the older {}: install OpenBao {current} there again, or update Keyholder",
            saved.bao.display(),
            openbao::VERSION
        )));
    }
    if install || openbao::path(dir).is_file() {
        saved.bao = openbao::install(dir).await?;
        saved.bao_version = openbao::VERSION.to_owned();
        save(dir, saved)?;
        return Ok(());
    }
    if exists {
        return Ok(());
    }
    Err(Error::other(format!(
        "OpenBao is not at {}: run `keyholder-mcp setup` to install it",
        saved.bao.display()
    )))
}

/// The version the running vault reports.
async fn running_version(api: &Api) -> Option<String> {
    let st = api
        .call(Method::GET, "sys/seal-status", None, None)
        .await
        .ok()?;
    st["version"]
        .as_str()
        .map(|v| v.split(['+', '-']).next().unwrap_or(v).to_owned())
}

/// Stops the running vault through its pid file; `false` when it has none
/// (a vault started by Keyholder 0.8.0 or 0.8.1).
async fn stop(dir: &Path, api: &Api) -> Result<bool> {
    let pid = std::fs::read_to_string(dir.join(PID_FILE))
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .or_else(|| pid_by_config(dir));
    let Some(pid) = pid else {
        return Ok(false);
    };
    #[cfg(unix)]
    {
        let pid = libc::pid_t::try_from(pid).map_err(|e| Error::other(e.to_string()))?;
        // SAFETY: a signal to the process the vault's own pid file names.
        if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
            return Ok(false);
        }
    }
    #[cfg(windows)]
    {
        let killed = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !killed {
            return Ok(false);
        }
    }
    let deadline = tokio::time::Instant::now() + WAIT;
    while api.state().await.is_ok() {
        if tokio::time::Instant::now() >= deadline {
            return Err(Error::other("the vault did not stop for the upgrade"));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Integrated storage lets go of its files a moment after the port.
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(true)
}

/// The vault a Keyholder before 0.9 started, which wrote no pid file: the
/// one process whose command line names this vault's `bao.hcl`.
#[cfg(unix)]
fn pid_by_config(dir: &Path) -> Option<u32> {
    let config = format!("-config={}", dir.join("bao.hcl").display());
    let out = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "args="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let found: Vec<u32> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.split_whitespace().any(|w| w == config))
        .filter_map(|line| line.split_whitespace().next()?.parse().ok())
        .collect();
    match found[..] {
        [pid] => Some(pid),
        _ => None,
    }
}

/// Keyholder before 0.9 did not install OpenBao on Windows: no vault
/// there runs one of Keyholder's without a pid file.
#[cfg(not(unix))]
fn pid_by_config(_: &Path) -> Option<u32> {
    None
}

/// Moves a running vault of Keyholder's OpenBao to the pinned version:
/// installs it, stops the vault and starts it again with it. Prints what
/// runs.
async fn upgrade(dir: &Path, saved: &mut Saved) -> Result<()> {
    let api = Api::new(&saved.addr)?;
    let running = running_version(&api).await.unwrap_or_default();
    let ours = openbao::managed(dir, &saved.bao);
    if !ours {
        println!(
            "OpenBao:        {running} ({}, yours: Keyholder does not update it)",
            saved.bao.display()
        );
        return Ok(());
    }
    if !openbao::newer(openbao::VERSION, &running) {
        println!("OpenBao:        {running}");
        if saved.bao == openbao::path(dir) {
            prune(dir);
        }
        return Ok(());
    }
    binary(dir, saved, true).await?;
    if saved.bao != openbao::path(dir) {
        println!("OpenBao:        {running}");
        return Ok(());
    }
    if !stop(dir, &api).await? {
        println!(
            "OpenBao:        {running} running; {} installed, used from the vault's next start",
            openbao::VERSION
        );
        return Ok(());
    }
    ensure_running(saved, false).await?;
    prune(dir);
    let now = running_version(&api).await.unwrap_or_default();
    println!("OpenBao:        {running} -> {now}");
    Ok(())
}

/// Removes the OpenBao binaries of Keyholder's that the vault no longer
/// runs: every version but the pinned one.
fn prune(dir: &Path) {
    let bin = dir.join("bin");
    let Ok(entries) = std::fs::read_dir(&bin) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == bin.join(openbao::VERSION) {
            continue;
        }
        let _ = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
    }
}

/// The person's own session with the personal vault: writes the project.
pub async fn admin(saved: &Saved) -> Result<Store> {
    ensure_running(saved, true).await?;
    let cfg = bao::Config {
        addr: saved.addr.clone(),
        token: Some(saved.admin_token.clone()),
        ..bao::Config::default()
    };
    Store::open(&cfg, MOUNT, &saved.scope).await
}

/// The vault settings of the MCP server: a new token that only reads the
/// project, made with the admin token, which stays in this function.
pub async fn agent_config(saved: &Saved) -> Result<bao::Config> {
    ensure_running(saved, false).await?;
    let api = Api::new(&saved.addr)?;
    let created = api
        .call(
            Method::POST,
            "auth/token/create-orphan",
            Some(&saved.admin_token),
            Some(json!({
                "policies": [format!("{}-read", saved.scope)],
                "period": AGENT_TTL,
                "display_name": "keyholder-agent",
            })),
        )
        .await
        .map_err(|e| e.context("make the agent's token"))?;
    let token = created["auth"]["client_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::other("the vault did not return the agent's token"))?;
    Ok(bao::Config {
        addr: saved.addr.clone(),
        token: Some(token.to_owned()),
        ..bao::Config::default()
    })
}

/// Renews the agent's token while the server runs: it is periodic, so it
/// lasts as long as the server, and expires `AGENT_TTL` after it stops.
pub async fn keep_renewed(addr: String, token: String) {
    let Ok(api) = Api::new(&addr) else { return };
    loop {
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
        if let Err(e) = api
            .call(Method::POST, "auth/token/renew-self", Some(&token), None)
            .await
        {
            crate::clock::log(format!("personal vault: renew the agent's token: {e}"));
        }
    }
}

/// Runs `setup`, `set`, `ls`, `rm` or `allow`.
pub async fn run(command: &str, args: &[String]) -> i32 {
    let done = match command {
        "setup" => setup(args).await,
        "set" => set(args).await,
        "ls" | "list" => list(args).await,
        "rm" | "remove" => remove(args).await,
        "allow" => allow(args),
        _ => Err(Error::other(USAGE)),
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("keyholder-mcp {command}: {e}");
            1
        }
    }
}

fn need_setup() -> Error {
    Error::other("no personal vault yet: run `keyholder-mcp setup` first")
}

fn loaded() -> Result<Saved> {
    load()?.ok_or_else(need_setup)
}

/// `GROUP/NAME` or `NAME`: the secret's path in the project and the field.
fn split_name(name: &str, scope: &str) -> Result<(String, String)> {
    let name = name.trim().trim_matches('/');
    let (group, key) = name.rsplit_once('/').unwrap_or((GROUP, name));
    let path = format!("{scope}/{group}");
    if refs::valid_key(key).is_err() || refs::valid_path(&path).is_err() {
        return Err(Error::other(format!(
            "{name:?}: use letters, digits and _ . @ - in a name, and / only between a group and the name (work/STRIPE_KEY)"
        )));
    }
    Ok((path, key.to_owned()))
}

async fn setup(args: &[String]) -> Result<()> {
    let mut client = true;
    for arg in args {
        match arg.as_str() {
            "--no-client" => client = false,
            _ => return Err(Error::other(USAGE)),
        }
    }
    let dir = home().ok_or_else(|| Error::other("set KEYHOLDER_HOME: no home directory"))?;
    let mut saved = match load()? {
        Some(saved) => {
            ensure_running(&saved, true).await?;
            println!("Personal vault: {} (running)", saved.addr);
            loaded()?
        }
        None => create(&dir).await?,
    };
    upgrade(&dir, &mut saved).await?;
    println!("Directory:      {}", dir.display());
    println!("Project:        {}", saved.scope);
    println!("Allowed:        {}", saved.allow.join(" "));
    if client {
        register();
    }
    println!();
    println!("Keep a value:   keyholder-mcp set OPENAI_API_KEY");
    println!(
        "The agent uses: {{{{vault://{}/{GROUP}/OPENAI_API_KEY}}}}",
        saved.scope
    );
    Ok(())
}

async fn create(dir: &Path) -> Result<Saved> {
    let data = dir.join("data");
    if std::fs::read_dir(&data).is_ok_and(|mut d| d.next().is_some()) {
        // A vault made before, whose keyholder.json is gone: nothing here
        // is touched, so putting the file back brings it back.
        return Err(Error::other(format!(
            "{} holds a vault's data but no {FILE}: put {FILE} back, or move {} away to start a new vault",
            dir.display(),
            data.display()
        )));
    }
    std::fs::create_dir_all(&data)
        .map_err(|e| Error::other(format!("create {}: {e}", dir.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    let bao = find_bao(dir).await?;
    let port = free_port();
    let addr = format!("http://127.0.0.1:{port}");
    std::fs::write(dir.join("bao.hcl"), server_config(dir, port))
        .map_err(|e| Error::other(format!("write bao.hcl: {e}")))?;
    let mut child = spawn(&bao, dir)?;
    match initialize(dir, bao, &addr).await {
        Ok(saved) => Ok(saved),
        Err(e) => {
            // Nothing half made stays behind: the next setup starts clean.
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_dir_all(dir.join("data"));
            let _ = std::fs::remove_file(dir.join(FILE));
            Err(e)
        }
    }
}

async fn initialize(dir: &Path, bao: PathBuf, addr: &str) -> Result<Saved> {
    let api = Api::new(addr)?;
    let (initialized, _) = wait_up(&api).await?;
    if initialized {
        return Err(Error::other(format!(
            "{} already holds an initialized vault without {FILE}; move it away and run setup again",
            dir.display()
        )));
    }
    let init = api
        .call(
            Method::PUT,
            "sys/init",
            None,
            Some(json!({ "secret_shares": 1, "secret_threshold": 1 })),
        )
        .await?;
    let unseal_key = init["keys_base64"][0]
        .as_str()
        .ok_or_else(|| Error::other("the vault returned no unseal key"))?
        .to_owned();
    let root = init["root_token"]
        .as_str()
        .ok_or_else(|| Error::other("the vault returned no root token"))?
        .to_owned();
    let mut saved = Saved {
        addr: addr.to_owned(),
        bao_version: if bao == openbao::path(dir) {
            openbao::VERSION.to_owned()
        } else {
            openbao::version_of(&bao).unwrap_or_default()
        },
        bao,
        unseal_key,
        admin_token: String::new(),
        scope: SCOPE.to_owned(),
        allow: DEFAULT_ALLOW.iter().map(|s| (*s).to_owned()).collect(),
    };
    api.unseal(&saved.unseal_key).await?;
    api.wait_active().await?;
    let root = Some(root.as_str());
    let steps: [(&str, Value); 3] = [
        (
            "sys/mounts/secret",
            json!({ "type": "kv", "options": { "version": "2" } }),
        ),
        ("sys/auth/token/tune", json!({ "max_lease_ttl": ADMIN_TTL })),
        (
            "sys/policies/acl/keyholder-admin",
            json!({ "policy": admin_policy(SCOPE) }),
        ),
    ];
    for (path, body) in steps {
        api.call(Method::POST, path, root, Some(body)).await?;
    }
    let store = Store::open(
        &bao::Config {
            addr: addr.to_owned(),
            token: root.map(str::to_owned),
            ..bao::Config::default()
        },
        MOUNT,
        SCOPE,
    )
    .await?;
    store
        .write_policy(&format!("{SCOPE}-read"), &store.read_policy())
        .await?;
    let created = api
        .call(
            Method::POST,
            "auth/token/create-orphan",
            root,
            Some(json!({
                "policies": [ADMIN_POLICY],
                "ttl": ADMIN_TTL,
                "display_name": "keyholder-admin",
            })),
        )
        .await?;
    saved.admin_token = created["auth"]["client_token"]
        .as_str()
        .ok_or_else(|| Error::other("the vault returned no admin token"))?
        .to_owned();
    save(dir, &saved)?;
    // Nothing needs the root token again.
    api.call(Method::POST, "auth/token/revoke-self", root, None)
        .await?;
    println!("Personal vault: {addr} (created, unsealed, root token revoked)");
    Ok(saved)
}

/// The port to listen on, the usual one when it is free, with the next one
/// free too for the storage's cluster traffic.
fn free_port() -> u16 {
    let free = |p: u16| {
        p < u16::MAX
            && std::net::TcpListener::bind(("127.0.0.1", p)).is_ok()
            && std::net::TcpListener::bind(("127.0.0.1", p + 1)).is_ok()
    };
    // Below the ranges systems hand out to outgoing connections, so another
    // program does not take it after a restart.
    (PORT..PORT + 200)
        .step_by(2)
        .find(|p| free(*p))
        .unwrap_or(PORT)
}

/// The `bao` of a new vault: the one `KEYHOLDER_BAO` names, or the pinned
/// release, downloaded and checked.
async fn find_bao(dir: &Path) -> Result<PathBuf> {
    if let Some(own) = std::env::var_os("KEYHOLDER_BAO").filter(|v| !v.is_empty()) {
        let own = PathBuf::from(own);
        if own.is_file() {
            return Ok(own);
        }
        let found = std::env::var_os("PATH")
            .and_then(|p| crate::runner::look_path(&own.to_string_lossy(), &p));
        return found
            .ok_or_else(|| Error::other(format!("KEYHOLDER_BAO: {} not found", own.display())));
    }
    openbao::install(dir).await
}

/// Registers the server in the clients found on this machine, and prints
/// the configuration for the others.
fn register() {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "keyholder-mcp".to_owned());
    let quiet = |cmd: &mut Command| {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    let on_path = |name: &str| {
        std::env::var_os("PATH")
            .and_then(|path| crate::runner::look_path(name, &path))
            .is_some()
    };
    // A vault outside the default directory: the client passes its place on.
    let custom = std::env::var("KEYHOLDER_HOME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| format!("KEYHOLDER_HOME={v}"));
    let (claude, codex) = if cfg!(windows) {
        ("claude.cmd", "codex.cmd")
    } else {
        ("claude", "codex")
    };
    let mut claude_add = vec!["mcp", "add", "--scope", "user"];
    let mut codex_add = vec!["mcp", "add"];
    if let Some(env) = &custom {
        claude_add.extend(["-e", env]);
        codex_add.extend(["--env", env]);
    }
    claude_add.extend(["keyholder", "--", &exe]);
    codex_add.extend(["keyholder", "--", &exe]);
    let claude_line = format!("claude {}", claude_add.join(" "));
    let codex_line = format!("codex {}", codex_add.join(" "));
    println!();
    if on_path(claude) {
        if quiet(Command::new(claude).args(["mcp", "get", "keyholder"])) {
            println!("Claude Code:    keyholder already registered");
        } else if quiet(Command::new(claude).args(&claude_add)) {
            println!(
                "Claude Code:    registered (keyholder, for every project); restart Claude Code"
            );
        } else {
            println!("Claude Code:    {claude_line}");
        }
    } else {
        println!("Claude Code:    {claude_line}");
    }
    if on_path(codex) {
        if quiet(Command::new(codex).args(["mcp", "get", "keyholder"])) {
            println!("Codex:          keyholder already registered");
        } else if quiet(Command::new(codex).args(&codex_add)) {
            println!("Codex:          registered (keyholder)");
        } else {
            println!("Codex:          {codex_line}");
        }
    }
    let mut server = json!({ "command": exe });
    if let Some(home) = custom
        .as_ref()
        .and_then(|e| e.strip_prefix("KEYHOLDER_HOME="))
    {
        server["env"] = json!({ "KEYHOLDER_HOME": home });
    }
    let json = json!({ "mcpServers": { "keyholder": server } });
    println!("Cursor and others, in mcp.json: {json}");
}

/// Reads the value: without echo from a terminal, or the whole of a pipe.
fn read_value(name: &str) -> Result<String> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        let mut text = String::new();
        stdin
            .lock()
            .read_to_string(&mut text)
            .map_err(|e| Error::other(format!("read the value: {e}")))?;
        return Ok(text.trim_end_matches(['\r', '\n']).to_owned());
    }
    eprint!("Value of {name} (not shown): ");
    let _ = std::io::stderr().flush();
    let _quiet = Silence::new();
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .map_err(|e| Error::other(format!("read the value: {e}")))?;
    eprintln!();
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// The terminal's attributes before the prompt, for the signal handler.
#[cfg(unix)]
static TERMINAL: std::sync::OnceLock<libc::termios> = std::sync::OnceLock::new();

/// Ctrl-C at the prompt: the echo comes back before the process ends.
#[cfg(unix)]
extern "C" fn restore_and_exit(_: libc::c_int) {
    // SAFETY: tcsetattr and _exit are async-signal-safe.
    unsafe {
        if let Some(t) = TERMINAL.get() {
            libc::tcsetattr(0, libc::TCSANOW, t);
        }
        libc::_exit(130);
    }
}

/// Turns the terminal's echo off while it lives.
struct Silence {
    #[cfg(unix)]
    saved: Option<libc::termios>,
    #[cfg(windows)]
    saved: Option<u32>,
}

#[cfg(windows)]
mod console {
    use std::ffi::c_void;
    pub const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    pub const ENABLE_ECHO_INPUT: u32 = 0x0004;
    /// The console's input mode before the prompt, for the Ctrl-C handler.
    pub static MODE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetStdHandle(which: u32) -> *mut c_void;
        pub fn GetConsoleMode(handle: *mut c_void, mode: *mut u32) -> i32;
        pub fn SetConsoleMode(handle: *mut c_void, mode: u32) -> i32;
        pub fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }

    /// Ctrl-C at the prompt: the echo comes back before the process ends.
    pub unsafe extern "system" fn restore_and_exit(_: u32) -> i32 {
        // SAFETY: restores the mode read before the prompt on this
        // process's own standard input.
        unsafe {
            if let Some(mode) = MODE.get() {
                SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), *mode);
            }
        }
        std::process::exit(130);
    }
}

impl Silence {
    fn new() -> Self {
        #[cfg(unix)]
        {
            // SAFETY: tcgetattr and tcsetattr on standard input, with a
            // termios this function owns.
            unsafe {
                let mut t: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(0, &raw mut t) != 0 {
                    return Self { saved: None };
                }
                let saved = t;
                let _ = TERMINAL.set(saved);
                let handler = restore_and_exit as extern "C" fn(libc::c_int) as libc::sighandler_t;
                libc::signal(libc::SIGINT, handler);
                libc::signal(libc::SIGTERM, handler);
                t.c_lflag &= !libc::ECHO;
                libc::tcsetattr(0, libc::TCSANOW, &raw const t);
                Self { saved: Some(saved) }
            }
        }
        #[cfg(windows)]
        {
            use console::*;
            // SAFETY: console calls on this process's own standard input,
            // with a mode this function owns.
            unsafe {
                let input = GetStdHandle(STD_INPUT_HANDLE);
                let mut mode = 0u32;
                if input.is_null()
                    || input as isize == -1
                    || GetConsoleMode(input, &raw mut mode) == 0
                {
                    return Self { saved: None };
                }
                let _ = MODE.set(mode);
                SetConsoleCtrlHandler(Some(restore_and_exit), 1);
                SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT);
                Self { saved: Some(mode) }
            }
        }
        #[cfg(not(any(unix, windows)))]
        Self {}
    }
}

impl Drop for Silence {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(t) = self.saved {
            // SAFETY: restores the attributes read in `new`.
            unsafe {
                libc::tcsetattr(0, libc::TCSANOW, &raw const t);
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                libc::signal(libc::SIGTERM, libc::SIG_DFL);
            }
        }
        #[cfg(windows)]
        if let Some(mode) = self.saved {
            use console::*;
            // SAFETY: restores the mode read in `new`.
            unsafe {
                SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), mode);
                SetConsoleCtrlHandler(Some(restore_and_exit), 0);
            }
        }
    }
}

async fn set(args: &[String]) -> Result<()> {
    let [name] = args else {
        return Err(Error::other(
            "usage: keyholder-mcp set [GROUP/]NAME   (the value is asked, or read from a pipe; never an argument, which would stay in the shell's history)",
        ));
    };
    let saved = loaded()?;
    let (path, key) = split_name(name, &saved.scope)?;
    let value = read_value(&key)?;
    let store = admin(&saved).await?;
    store.put_value(&path, &key, &value).await?;
    println!("Kept. The agent uses: {{{{vault://{path}/{key}}}}}");
    Ok(())
}

async fn list(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err(Error::other("usage: keyholder-mcp ls"));
    }
    let saved = loaded()?;
    let entries = admin(&saved).await?.list().await?;
    if entries.is_empty() {
        println!("Nothing kept yet: keyholder-mcp set NAME");
    }
    for entry in entries {
        println!("{{{{{}}}}}", entry.reference);
    }
    Ok(())
}

async fn remove(args: &[String]) -> Result<()> {
    let [name] = args else {
        return Err(Error::other("usage: keyholder-mcp rm [GROUP/]NAME"));
    };
    let saved = loaded()?;
    let (path, key) = split_name(name, &saved.scope)?;
    admin(&saved)
        .await?
        .remove_value(&path, &key)
        .await
        .map_err(|e| {
            Error::other(format!(
                "vault://{path}/{key}: {e} (keyholder-mcp ls lists the names)"
            ))
        })?;
    println!("Removed {{{{vault://{path}/{key}}}}}");
    Ok(())
}

fn allow(args: &[String]) -> Result<()> {
    let mut saved = loaded()?;
    let dir = home().ok_or_else(need_setup)?;
    let (remove, names) = match args.split_first() {
        Some((flag, rest)) if flag == "--remove" => (true, rest),
        _ => (false, args),
    };
    for name in names {
        if name.is_empty() || name.contains(['/', '\\', ',']) || name.contains(char::is_whitespace)
        {
            return Err(Error::other(format!(
                "{name:?}: a command name, without a path"
            )));
        }
        if remove {
            saved.allow.retain(|a| a != name);
        } else if !saved.allow.contains(name) {
            saved.allow.push(name.clone());
        }
    }
    if !names.is_empty() {
        save(&dir, &saved)?;
    }
    println!("Allowed: {}", saved.allow.join(" "));
    if !names.is_empty() {
        println!("Restart the agent's client for the change to apply.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_goes_to_the_default_group_or_its_own() {
        assert_eq!(
            split_name("OPENAI_API_KEY", "me").unwrap(),
            ("me/keys".to_owned(), "OPENAI_API_KEY".to_owned())
        );
        assert_eq!(
            split_name("work/STRIPE_KEY", "me").unwrap(),
            ("me/work".to_owned(), "STRIPE_KEY".to_owned())
        );
        assert!(split_name("a b", "me").is_err());
        assert!(split_name("../x/KEY", "me").is_err());
    }

    #[test]
    fn the_server_listens_on_the_loopback_only() {
        let text = server_config(Path::new("/data/kh"), 18200);
        assert!(text.contains("address         = \"127.0.0.1:18200\""));
        assert!(text.contains("cluster_address = \"127.0.0.1:18201\""));
        assert!(text.contains("path    = \"/data/kh/data\""));
    }

    #[test]
    fn the_admin_policy_stays_in_the_project() {
        let text = admin_policy("me");
        assert!(text.contains("secret/data/me/*"));
        assert!(!text.contains("\"secret/data/*\""));
        assert!(!text.contains("sys/policies/acl/*"));
    }

    #[test]
    fn no_interpreter_is_allowed_by_default() {
        for shell in [
            "sh", "bash", "python", "python3", "node", "perl", "ruby", "env",
        ] {
            assert!(!DEFAULT_ALLOW.contains(&shell), "{shell}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_saved_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let saved = Saved {
            addr: "http://127.0.0.1:1".into(),
            bao: PathBuf::from("bao"),
            bao_version: openbao::VERSION.into(),
            unseal_key: "fake".into(),
            admin_token: "fake".into(),
            scope: "me".into(),
            allow: vec!["curl".into()],
        };
        save(dir.path(), &saved).unwrap();
        let mode = std::fs::metadata(dir.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
