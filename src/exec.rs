//! `keyholder-mcp exec`: a launcher for a long-running process (a service on
//! the host) whose secrets come from the vault at start and live only in that
//! process's environment. Nothing is written to disk.

use std::collections::{BTreeMap, HashSet};
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::Instant;

use crate::bao::{self, Store};
use crate::clock::{self, log};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::refs::{self, Ref, RefKind};
use crate::runner::{filter_env, is_reserved};

pub const USAGE: &str = "usage: keyholder-mcp exec [-e NAME=TEMPLATE]... -- command [args...]

Runs command with NAME set to TEMPLATE, where {{vault://path/KEY}} and
{{bao://path#field}} are resolved from the vault at start. The values go to
the child's environment only: no file, no argument, no shell. BAO_*, VAULT_*
and KEYHOLDER_* never reach the child. Signals are forwarded; the exit code
is the child's. Dynamic leases are revoked when the child exits.

  keyholder-mcp exec -e UPSTREAM_BEARER='{{vault://my-project/prod/API_KEY}}' -- ./server --port 8080

Limits: the value is visible to any process of the same OS user (for example
through /proc). Passing it on to docker run -e puts it in docker inspect.";

/// The parsed command line: the `-e` entries and the command to start.
#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub specs: Vec<String>,
    pub command: Vec<String>,
}

/// Parses `[-e NAME=TEMPLATE]... [--] command [args...]`. Flags end at `--`
/// or at the first argument that is not one. `None` means the usage text.
pub fn parse_args(args: &[String]) -> Option<Invocation> {
    let mut specs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        i += 1;
        match arg {
            "--" => break,
            "-e" | "--e" => {
                specs.push(args.get(i)?.clone());
                i += 1;
            }
            _ if arg.starts_with("-e=") || arg.starts_with("--e=") => {
                specs.push(arg.split_once('=')?.1.to_owned());
            }
            _ if arg.starts_with('-') && arg.len() > 1 => return None, // -h, or a flag that does not exist
            _ => {
                i -= 1;
                break;
            }
        }
    }
    let command = args[i..].to_vec();
    (!command.is_empty() && !specs.is_empty()).then_some(Invocation { specs, command })
}

/// The exec subcommand. Returns the process exit code.
pub async fn run(args: &[String], cfg: &Config, vault: &bao::Config) -> i32 {
    let Some(inv) = parse_args(args) else {
        eprintln!("{USAGE}");
        return 2;
    };
    // Signals belong to the child from the first moment: they are captured
    // before anything starts, so none can kill the launcher in between, and
    // forwarded as received once the child runs, so the service shuts down
    // its own way.
    let mut signals = match Signals::new() {
        Ok(s) => s,
        Err(e) => {
            log(format!("signal handlers: {e}"));
            return 2;
        }
    };

    let prepared = tokio::select! {
        p = prepare(&inv, cfg, vault) => p,
        _ = signals.next() => {
            log("interrupted before the command started");
            return 2;
        }
    };
    let (launch, env, used) = match prepared {
        Ok(p) => p,
        Err(e) => {
            log(e);
            return 2;
        }
    };

    let program = &inv.command[0];
    let start = Instant::now();
    let spawned = tokio::process::Command::new(program)
        .args(&inv.command[1..])
        .env_clear()
        .envs(env)
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            log(format!("start {program:?}: {e}"));
            launch.finish().await;
            return 2;
        }
    };
    let pid = child.id().unwrap_or(0);
    let status = loop {
        tokio::select! {
            status = child.wait() => break status,
            Some(signal) = signals.next() => forward(pid, signal),
        }
    };
    let code = exit_code(status);
    // Audit: command, references, exit code, duration. Never values.
    let refs = used
        .iter()
        .map(Ref::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    log(format!(
        "audit exec cmd={program:?} refs=[{refs}] pid={pid} exit={code} dur={}",
        clock::short(start.elapsed())
    ));
    launch.finish().await;
    code
}

/// The session of one launch: what must be released when the child exits.
/// There is none when every reference is an `ext://` one.
struct Launch {
    run: Option<bao::Run>,
}

impl Launch {
    async fn finish(mut self) {
        if let Some(run) = &mut self.run {
            for note in run.finish().await {
                log(note);
            }
        }
    }
}

/// Opens the session and resolves the child's environment.
async fn prepare(
    inv: &Invocation,
    cfg: &Config,
    vault: &bao::Config,
) -> Result<(Launch, Vec<(String, String)>, Vec<Ref>)> {
    // A launch whose references are all ext:// ones needs no vault.
    let run = if inv.specs.iter().any(|spec| refs::needs_vault(spec)) {
        let store = Store::open(vault, &cfg.mount, &cfg.scope)
            .await
            .map_err(|e| e.context("session not opened"))?;
        Some(Arc::new(store).begin())
    } else {
        None
    };
    let mut launch = Launch { run };
    let mut resolver = Guarded {
        scope: &cfg.scope,
        dynamic: cfg.dynamic.iter().cloned().collect(),
        run: launch.run.as_mut(),
        providers: &cfg.providers,
    };
    let built = build_env(filter_env(None), &inv.specs, &mut resolver).await;
    match built {
        Ok((env, used)) => Ok((launch, env, used)),
        Err(e) => {
            launch.finish().await;
            Err(e)
        }
    }
}

/// Resolves from the vault only what the policy allows.
struct Guarded<'a> {
    scope: &'a str,
    dynamic: HashSet<String>,
    run: Option<&'a mut bao::Run>,
    providers: &'a crate::provider::Providers,
}

impl refs::Resolver for Guarded<'_> {
    async fn resolve(&mut self, r: &Ref) -> Result<String> {
        check_policy(self.scope, &self.dynamic, r)?;
        if r.kind == RefKind::External {
            return self.providers.resolve(r).await;
        }
        match &mut self.run {
            Some(run) => run.resolve(r).await,
            None => Err(Error::other("session not opened")),
        }
    }
}

/// Applies the same policy as `keyholder_run` before touching the vault: a
/// `vault://` reference must be inside `KEYHOLDER_SCOPE`, and a `bao://` path
/// must be listed in `KEYHOLDER_DYNAMIC`. A `kh://` value belongs to the MCP
/// session that received it, which this process is not.
pub fn check_policy(scope: &str, dynamic: &HashSet<String>, r: &Ref) -> Result<()> {
    match r.kind {
        RefKind::Dynamic if !dynamic.contains(&r.path) => Err(Error::other(format!(
            "dynamic path not in KEYHOLDER_DYNAMIC: {}",
            r.path
        ))),
        RefKind::Stored if !r.in_scope(scope) => Err(Error::other(format!(
            "reference outside KEYHOLDER_SCOPE {scope:?}"
        ))),
        RefKind::Temporary => Err(Error::other(
            "a kh:// value belongs to the MCP session that received it; exec cannot read it",
        )),
        _ => Ok(()),
    }
}

/// Returns `base` without the vault variables, plus one entry per
/// NAME=TEMPLATE with its placeholders resolved. Names must be plain and
/// never reserved. It also returns the references used.
pub async fn build_env(
    base: Vec<(String, String)>,
    specs: &[String],
    resolver: &mut impl refs::Resolver,
) -> Result<(Vec<(String, String)>, Vec<Ref>)> {
    let mut used = Vec::new();
    let mut set = BTreeMap::new();
    for (i, spec) in specs.iter().enumerate() {
        let Some((name, template)) = spec
            .split_once('=')
            .filter(|(n, _)| !n.is_empty() && !n.contains([' ', '\t']))
        else {
            // Never echo the spec: a malformed one may carry a literal secret.
            return Err(Error::other(format!(
                "-e entry {}: expects NAME=TEMPLATE with a plain NAME",
                i + 1
            )));
        };
        if is_reserved(name) {
            return Err(Error::other(format!("{name} is reserved")));
        }
        if !refs::has_placeholder(template) {
            return Err(Error::other(format!(
                "{name} has no {{{{vault://...}}}} placeholder; exec is for secrets only"
            )));
        }
        let (value, refs) = refs::expand(template, resolver)
            .await
            .map_err(|e| e.context(name))?;
        set.insert(name.to_owned(), value);
        used.extend(refs);
    }
    let mut env: Vec<(String, String)> = base
        .into_iter()
        .filter(|(name, _)| !is_reserved(name) && !set.contains_key(name))
        .collect();
    env.extend(set);
    Ok((env, used))
}

/// Maps the result of waiting for the child to the launcher's exit code: the
/// child's own code; 128 + signal number when a signal killed it (the shell
/// convention, so a supervisor sees the same thing); 1 for any other failure.
pub fn exit_code(status: std::io::Result<ExitStatus>) -> i32 {
    let Ok(status) = status else { return 1 };
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

/// The signals a supervisor sends to stop a service.
#[cfg(unix)]
struct Signals {
    interrupt: tokio::signal::unix::Signal,
    terminate: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl Signals {
    fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// The number of the next signal received.
    async fn next(&mut self) -> Option<i32> {
        tokio::select! {
            s = self.interrupt.recv() => s.map(|()| libc::SIGINT),
            s = self.terminate.recv() => s.map(|()| libc::SIGTERM),
        }
    }
}

#[cfg(unix)]
fn forward(pid: u32, signal: i32) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    if pid <= 0 {
        return; // never signal a process group by accident
    }
    // SAFETY: kill only sends a signal; pid is the child this process started
    // and is still waiting for, so the number cannot have been reused.
    if unsafe { libc::kill(pid, signal) } != 0 {
        log(format!(
            "forward signal {signal} to pid {pid}: {}",
            std::io::Error::last_os_error()
        ));
    }
}

/// On Windows the console delivers Ctrl+C to the child itself; this process
/// only has to survive it and keep waiting.
#[cfg(not(unix))]
struct Signals;

#[cfg(not(unix))]
impl Signals {
    fn new() -> std::io::Result<Self> {
        Ok(Self)
    }

    async fn next(&mut self) -> Option<i32> {
        tokio::signal::ctrl_c().await.ok().map(|()| 2)
    }
}

#[cfg(not(unix))]
fn forward(_pid: u32, _signal: i32) {}

#[cfg(test)]
mod tests;
