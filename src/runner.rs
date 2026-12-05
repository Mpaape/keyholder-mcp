//! Runs allowed commands with secrets resolved only at execution time (late
//! binding).
//!
//! The command runs without a shell: arguments go to the process as a list,
//! so special characters in a secret are never interpreted as code. The
//! output comes back with the values that were used masked.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::askpass::{self, Answer};
use crate::error::{Error, Kind, Result};
use crate::mask::Masker;
use crate::refs::{self, Ref, RefKind};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Bytes kept per stream (stdout and stderr).
pub const DEFAULT_MAX_OUTPUT: usize = 64 * 1024;

/// How long the cleanup after a run may take.
const FINISH_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the output of an exited command is still read, for the case of a
/// descendant that keeps the pipe open.
const DRAIN_GRACE: Duration = Duration::from_secs(2);

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Resolves the references of one run. `finish` is called once the command
/// ends (or the run is refused after the session was opened); it releases
/// what the run created, such as dynamic credential leases, and returns notes
/// for the agent. Errors must not contain a value.
pub trait Session: Send {
    fn resolve<'a>(&'a mut self, r: &'a Ref) -> BoxFuture<'a, Result<String>>;
    fn finish(&mut self) -> BoxFuture<'_, Vec<String>>;
}

/// Reads, again at most every `PRELOAD_EVERY`, the values the output of any run must not
/// show even when the run names no reference: the project's stored values.
pub type Preload = Box<dyn Fn() -> BoxFuture<'static, Vec<(String, String)>> + Send + Sync>;

/// Values earlier runs of this server resolved, and what the preload read,
/// each with the reference it is labelled by. A command can save a value
/// somewhere (a login file of gh or the AWS CLI) and a later run print it
/// without naming the reference: these keep it hidden there too.
#[derive(Default)]
pub struct Known(tokio::sync::Mutex<KnownValues>);

#[derive(Default)]
struct KnownValues {
    values: Vec<(String, String)>,
    /// When the preload last read the vault; `None` before the first run.
    loaded: Option<std::time::Instant>,
}

/// How long the preloaded values stand before a run reads them again, so a
/// value stored while the server runs is hidden from the next runs too.
const PRELOAD_EVERY: Duration = Duration::from_secs(5);

/// Variables that hold a credential of a command-line tool. Inherited from
/// the server's own environment they would reach the command without a
/// reference, and the tool would print them unmasked (`gh auth token`,
/// `aws configure export-credentials`); a run gets them only from its
/// request.
pub const INHERITED_CREDENTIALS: &[&str] = &[
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_SECURITY_TOKEN",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_OAUTH_ACCESS_TOKEN",
    "CLOUDSDK_AUTH_ACCESS_TOKEN_FILE",
    "CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE",
];

/// The execution policy.
pub struct Runner {
    /// Allowed commands, by exact name.
    pub allow: BTreeSet<String>,
    /// Path prefix accepted in `vault://` references; empty accepts all.
    pub scope: String,
    /// `bao://` paths that may be read, by exact path.
    pub dynamic: HashSet<String>,
    /// Opens the resolution session of one run.
    pub begin: Box<dyn Fn() -> Box<dyn Session> + Send + Sync>,
    pub timeout: Duration,
    pub max_output: usize,
    /// The environment inherited by the child. `None` uses this process's.
    /// `BAO_*`, `VAULT_*` and `KEYHOLDER_*` variables are always removed.
    pub base_env: Option<Vec<(String, String)>>,
    /// Where commands are looked up. `None` uses this process's `PATH`.
    pub search_path: Option<OsString>,
    /// The program installed as the askpass helper of a run. `None` uses
    /// this executable, which answers when started under the helper's name.
    pub helper_program: Option<PathBuf>,
    /// The project's stored values, for the masker of every run.
    pub preload: Option<Preload>,
    pub known: Known,
}

/// What the agent asks for. Secrets only enter as placeholders.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub credentials: Vec<String>,
    /// Text for the command's standard input.
    #[serde(default)]
    pub stdin: Option<String>,
    /// Answers for a program that asks for a password through an askpass
    /// helper: ssh, sudo -A, git.
    #[serde(default)]
    pub askpass: Option<Askpass>,
    /// Private keys for an ssh-agent that lives only as long as the run.
    #[serde(default)]
    pub ssh_keys: Vec<String>,
    /// Answers for a program that asks on its terminal and nowhere else.
    /// The command then runs on a terminal of its own.
    #[serde(default)]
    pub prompts: Vec<Answer>,
}

/// The `askpass` field: one answer for every question, or a list of answers
/// each chosen by a word of the question.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Askpass {
    One(String),
    Many(Vec<Answer>),
}

/// What goes back to the agent. It never contains resolved values.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Output {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub refs_used: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub truncated: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub timed_out: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A refused or failed run, with the references it had already resolved, for
/// the audit line.
#[derive(Debug)]
pub struct Failure {
    pub error: Error,
    pub refs_used: Vec<String>,
}

const NOT_ALLOWED: &str = "command not in the allow list";

static ENV_NAME_RE: LazyLock<Regex> = LazyLock::new(|| crate::pattern(r"^[A-Za-z_][A-Za-z0-9_]*$"));

/// Matches `{{file:VAR}}`: the path of the temporary file that `files`
/// created for VAR, for tools that take a credential file as an argument
/// (`ssh -i`, `curl --key`, `curl -K`) rather than from a variable.
static FILE_PLACEHOLDER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern(r"\{\{\s*file:([A-Za-z_][A-Za-z0-9_]*)\s*\}\}"));

/// The state of one run's resolution: the session, the values already read
/// and the masker that hides them in the output.
struct Resolution<'a> {
    runner: &'a Runner,
    session: Box<dyn Session>,
    masker: Masker,
    used: Vec<String>,
    values: HashMap<String, String>,
}

impl refs::Resolver for Resolution<'_> {
    async fn resolve(&mut self, r: &Ref) -> Result<String> {
        match r.kind {
            RefKind::Dynamic if !self.runner.dynamic.contains(&r.path) => {
                return Err(Error::new(
                    Kind::DynamicNotAllowed,
                    format!(
                        "dynamic path not allowed: it must be listed in KEYHOLDER_DYNAMIC ({})",
                        r.path
                    ),
                ));
            }
            RefKind::Stored if !r.in_scope(&self.runner.scope) => {
                return Err(Error::new(
                    Kind::OutOfScope,
                    format!(
                        "reference outside the project scope ({})",
                        self.runner.scope
                    ),
                ));
            }
            _ => {}
        }
        let key = r.to_string();
        if let Some(v) = self.values.get(&key) {
            return Ok(v.clone());
        }
        let v = self.session.resolve(r).await?;
        self.masker.add(&v, &key);
        self.values.insert(key.clone(), v.clone());
        self.used.push(key);
        Ok(v)
    }
}

impl Resolution<'_> {
    async fn expand(&mut self, text: &str) -> Result<String> {
        Ok(refs::expand(text, self).await?.0)
    }

    async fn finish(&mut self) -> Vec<String> {
        // Cleanup has its own time limit, independent of the run's.
        tokio::time::timeout(FINISH_TIMEOUT, self.session.finish())
            .await
            .unwrap_or_else(|_| {
                vec![
                    "cleanup after the run timed out; dynamic credentials expire with their lease"
                        .to_owned(),
                ]
            })
    }
}

/// Everything the child process gets.
struct Prepared {
    args: Vec<String>,
    env: Vec<(String, String)>,
    stdin: Option<Vec<u8>>,
    /// What to type when the command asks on its terminal.
    prompts: Vec<pty::Prompt>,
    /// Stopped when dropped, before its socket goes with the directory.
    _agent: Option<agent::Agent>,
    /// Holds the temporary files; removed when dropped.
    _dir: Option<tempfile::TempDir>,
}

impl Runner {
    /// Validates the request, resolves the references, runs the command and
    /// masks the output.
    pub async fn run(&self, req: &Request) -> std::result::Result<Output, Failure> {
        let refuse = |error| Failure {
            error,
            refs_used: Vec::new(),
        };
        let cmd = &req.command;
        if cmd.is_empty()
            || refs::has_placeholder(cmd)
            || FILE_PLACEHOLDER_RE.is_match(cmd)
            || cmd.contains(['/', '\\'])
        {
            return Err(refuse(Error::new(
                Kind::NotAllowed,
                format!("{NOT_ALLOWED}: give only the command name"),
            )));
        }
        if !self.allow.contains(cmd) {
            let allowed = self
                .allow
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(refuse(Error::new(
                Kind::NotAllowed,
                format!("{NOT_ALLOWED}: {cmd:?} (allowed: {allowed})"),
            )));
        }
        let search = self
            .search_path
            .clone()
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let Some(program) = look_path(cmd, &search) else {
            return Err(refuse(Error::other(format!(
                "command {cmd:?} not found in PATH"
            ))));
        };

        let mut res = Resolution {
            runner: self,
            session: (self.begin)(),
            masker: Masker::default(),
            used: Vec::new(),
            values: HashMap::new(),
        };
        for (value, label) in self.known_values().await {
            res.masker.add(&value, &label);
        }
        let prepared = match self.prepare(req, &mut res).await {
            Ok(p) => p,
            Err(error) => {
                // A refused run still releases what it created.
                res.finish().await;
                return Err(Failure {
                    error,
                    refs_used: res.used,
                });
            }
        };

        let limit = if self.max_output == 0 {
            DEFAULT_MAX_OUTPUT
        } else {
            self.max_output
        };
        let timeout = if self.timeout.is_zero() {
            DEFAULT_TIMEOUT
        } else {
            self.timeout
        };
        // The output is masked first and cut after: what is read goes a
        // little past the limit, so a value that starts before the cut is
        // still whole when the masker looks at it.
        let capture = limit + res.masker.longest();
        let ran = if prepared.prompts.is_empty() {
            execute(&program, &prepared, timeout, capture).await
        } else {
            pty::run(&program, &prepared, timeout, capture).await
        };
        let notes = res.finish().await;
        self.remember(&res.values).await;
        drop(prepared); // the temporary files hold resolved values

        match ran {
            Ok(done) => {
                let (stdout, cut_out) = cut(res.masker.mask(&done.stdout), limit);
                let (stderr, cut_err) = cut(res.masker.mask(&done.stderr), limit);
                Ok(Output {
                    exit_code: done.exit_code,
                    stdout,
                    stderr,
                    refs_used: res.used,
                    truncated: done.truncated || cut_out || cut_err,
                    timed_out: done.timed_out,
                    notes,
                })
            }
            // A system message, masked to be safe.
            Err(e) => Err(Failure {
                error: Error::other(res.masker.mask(&format!("run {cmd:?}: {e}"))),
                refs_used: res.used,
            }),
        }
    }

    /// What every run's masker starts with: the preloaded values, read
    /// again when they are older than `PRELOAD_EVERY`, and those earlier
    /// runs resolved. A value once known stays known.
    async fn known_values(&self) -> Vec<(String, String)> {
        let mut known = self.known.0.lock().await;
        let stale = known.loaded.is_none_or(|at| at.elapsed() >= PRELOAD_EVERY);
        if let (true, Some(preload)) = (stale, &self.preload) {
            for (value, label) in preload().await {
                if !known.values.iter().any(|(v, _)| *v == value) {
                    known.values.push((value, label));
                }
            }
        }
        if stale {
            known.loaded = Some(std::time::Instant::now());
        }
        known.values.clone()
    }

    async fn remember(&self, values: &HashMap<String, String>) {
        let mut known = self.known.0.lock().await;
        for (label, value) in values {
            if !known.values.iter().any(|(v, _)| v == value) {
                known.values.push((value.clone(), label.clone()));
            }
        }
    }

    /// Resolves the placeholders into the child's arguments, environment and
    /// temporary files.
    async fn prepare(&self, req: &Request, res: &mut Resolution<'_>) -> Result<Prepared> {
        let Credentials {
            vars,
            files,
            optional,
            drop,
        } = expand_credentials(req)?;

        // One private directory per run, for everything that has to be a
        // file while the command runs.
        let dir = if files.is_empty() && req.askpass.is_none() && req.ssh_keys.is_empty() {
            None
        } else {
            Some(
                tempfile::Builder::new()
                    .prefix("keyholder-")
                    .tempdir()
                    .map_err(|e| Error::other(format!("temporary directory: {e}")))?,
            )
        };
        // Temporary files come first: {{file:VAR}} in args and env needs their paths.
        let mut file_paths = BTreeMap::new();
        if let Some(tmp) = &dir {
            for (i, (name, template)) in files.iter().enumerate() {
                check_name(name)?;
                if FILE_PLACEHOLDER_RE.is_match(template) {
                    return Err(Error::other(format!(
                        "files[{name}]: a file cannot contain {{{{file:...}}}}"
                    )));
                }
                let value = res.expand(template).await?;
                let path = tmp.path().join(format!("value-{i}"));
                write_private(&path, value.as_bytes())
                    .map_err(|e| Error::other(format!("write temporary file for {name}: {e}")))?;
                file_paths.insert(name.clone(), path.to_string_lossy().into_owned());
            }
        }

        let mut args = Vec::with_capacity(req.args.len());
        for a in &req.args {
            args.push(expand_file_paths(&res.expand(a).await?, &file_paths)?);
        }

        let mut env = drop_prefixes(filter_env(self.base_env.clone()), &drop);
        env.retain(|(name, _)| {
            !INHERITED_CREDENTIALS.contains(&name.to_ascii_uppercase().as_str())
        });
        for (name, template) in &vars {
            check_name(name)?;
            let value = match res.expand(template).await {
                Ok(v) => v,
                // For example AWS_SESSION_TOKEN with IAM user credentials.
                Err(_) if optional.contains(name) => continue,
                Err(e) => return Err(e),
            };
            if value.is_empty() && optional.contains(name) {
                continue;
            }
            env.push((name.clone(), expand_file_paths(&value, &file_paths)?));
        }
        env.extend(file_paths);

        let stdin = match &req.stdin {
            Some(template) => Some(res.expand(template).await?.into_bytes()),
            None => None,
        };
        if stdin.is_some() && !req.prompts.is_empty() {
            return Err(Error::other(
                "prompts gives the command a terminal as its input; stdin cannot be given too",
            ));
        }
        let mut prompts = Vec::with_capacity(req.prompts.len());
        for entry in &req.prompts {
            if entry.prompt.trim().is_empty() || refs::has_placeholder(&entry.prompt) {
                return Err(Error::other(
                    "prompts: each entry needs \"prompt\", a word of the question as the program prints it; a reference goes in \"answer\"",
                ));
            }
            prompts.push(pty::Prompt {
                word: entry.prompt.to_lowercase(),
                sensitive: refs::has_placeholder(&entry.answer),
                answer: res.expand(&entry.answer).await?,
            });
        }
        if let (Some(asked), Some(tmp)) = (&req.askpass, &dir) {
            let answers = self.answers(asked, res).await?;
            let program = match &self.helper_program {
                Some(program) => program.clone(),
                None => std::env::current_exe()
                    .map_err(|e| Error::other(format!("askpass: find this program: {e}")))?,
            };
            env.extend(askpass::install(tmp.path(), &answers, &program)?);
        }
        let mut agent = None;
        if let (false, Some(tmp)) = (req.ssh_keys.is_empty(), &dir) {
            let mut keys = Vec::with_capacity(req.ssh_keys.len());
            for template in &req.ssh_keys {
                keys.push(res.expand(template).await?);
            }
            let search = self
                .search_path
                .clone()
                .or_else(|| std::env::var_os("PATH"))
                .unwrap_or_default();
            let started = agent::Agent::start(tmp.path(), &keys, &search, &env).await?;
            env.push(("SSH_AUTH_SOCK".to_owned(), started.socket()));
            agent = Some(started);
        }
        Ok(Prepared {
            args,
            env,
            stdin,
            prompts,
            _agent: agent,
            _dir: dir,
        })
    }

    /// The askpass answers with their references resolved. A reference is a
    /// value, so it goes in the answer, never in the word that picks it.
    async fn answers(&self, asked: &Askpass, res: &mut Resolution<'_>) -> Result<Vec<Answer>> {
        let list = match asked {
            Askpass::One(answer) => vec![Answer {
                prompt: String::new(),
                answer: answer.clone(),
            }],
            Askpass::Many(list) => list.clone(),
        };
        let mut answers = Vec::with_capacity(list.len());
        for entry in list {
            if refs::has_placeholder(&entry.prompt) {
                return Err(Error::other(
                    "askpass: a reference goes in \"answer\", not in \"prompt\"",
                ));
            }
            answers.push(Answer {
                prompt: entry.prompt,
                answer: res.expand(&entry.answer).await?,
            });
        }
        Ok(answers)
    }
}

/// The text cut to `limit` bytes, on a character boundary, and whether
/// anything was left out.
fn cut(mut text: String, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text, false);
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    (text, true)
}

fn check_name(name: &str) -> Result<()> {
    if !ENV_NAME_RE.is_match(name) || is_reserved(name) {
        return Err(Error::other(format!("variable name not allowed: {name:?}")));
    }
    Ok(())
}

/// Writes a file only its owner can read.
pub(crate) fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(data)
}

/// What the finished command left.
struct Done {
    exit_code: i32,
    stdout: String,
    stderr: String,
    truncated: bool,
    timed_out: bool,
}

/// Starts the command without a shell and waits for it, up to `timeout`.
async fn execute(
    program: &Path,
    p: &Prepared,
    timeout: Duration,
    limit: usize,
) -> std::io::Result<Done> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(&p.args)
        .env_clear()
        .envs(p.env.iter().map(|(k, v)| (k, v)))
        .stdin(if p.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // A group of its own, so a timeout ends what the command started too.
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn()?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(std::io::Error::other(
            "the command started without its output pipes",
        ));
    };
    if let (Some(input), Some(mut stdin)) = (p.stdin.clone(), child.stdin.take()) {
        // Written while the output is read, so neither side waits for the
        // other; the pipe closes when everything is written. A command that
        // does not read its input just closes it.
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let _ = stdin.write_all(&input).await;
        });
    }
    let out = Capture::start(stdout, limit);
    let err = Capture::start(stderr, limit);

    let mut timed_out = false;
    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => status?,
        Err(_) => {
            timed_out = true;
            // Best effort: the process may have exited in the meantime.
            kill_group(&child);
            let _ = child.start_kill();
            child.wait().await?
        }
    };
    let (stdout, cut_out) = out.finish().await;
    let (stderr, cut_err) = err.finish().await;
    Ok(Done {
        // No code means a signal ended the process.
        exit_code: status.code().unwrap_or(-1),
        stdout,
        stderr,
        truncated: cut_out || cut_err,
        timed_out,
    })
}

/// Ends every process of the command's group.
#[cfg(unix)]
fn kill_group(child: &tokio::process::Child) {
    if let Some(pid) = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok()) {
        // SAFETY: killpg only sends a signal; the group is the one this
        // command was started as the leader of, and it has not been waited
        // for yet, so the id still names it.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
    }
}

#[cfg(not(unix))]
fn kill_group(_child: &tokio::process::Child) {}

/// Reads a stream in the background, keeping up to `max` bytes and
/// discarding the rest.
struct Capture {
    kept: Arc<Mutex<(Vec<u8>, bool)>>,
    task: tokio::task::JoinHandle<()>,
}

impl Capture {
    fn start(mut stream: impl AsyncRead + Unpin + Send + 'static, max: usize) -> Self {
        let kept = Arc::new(Mutex::new((Vec::new(), false)));
        let sink = Arc::clone(&kept);
        let task = tokio::spawn(async move {
            let mut buf = [0u8; 8192];
            while let Ok(n) = stream.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                let mut guard = sink.lock().unwrap_or_else(|p| p.into_inner());
                let room = max.saturating_sub(guard.0.len());
                guard.0.extend_from_slice(&buf[..n.min(room)]);
                guard.1 |= n > room;
            }
        });
        Self { kept, task }
    }

    /// The text read and whether anything was left out. The command has
    /// exited: what is still in the pipe is read, but a descendant that keeps
    /// the pipe open does not hold the run forever.
    async fn finish(self) -> (String, bool) {
        let abort = self.task.abort_handle();
        let drained = tokio::time::timeout(DRAIN_GRACE, self.task).await.is_ok();
        abort.abort();
        let guard = self.kept.lock().unwrap_or_else(|p| p.into_inner());
        (
            String::from_utf8_lossy(&guard.0).into_owned(),
            guard.1 || !drained,
        )
    }
}

/// `env`, `files` and the `credentials` presets merged into what to set.
#[derive(Debug, Default)]
struct Credentials {
    vars: BTreeMap<String, String>,
    files: BTreeMap<String, String>,
    /// Variables that may be left out when their field is absent.
    optional: BTreeSet<String>,
    /// Inherited variable prefixes to drop, so a preset never mixes with
    /// credentials from the parent environment.
    drop: Vec<&'static str>,
}

impl Credentials {
    fn set(&mut self, file: bool, name: &str, value: String) -> Result<()> {
        if self.vars.contains_key(name) || self.files.contains_key(name) {
            return Err(Error::other(format!(
                "variable {name} is set twice (credentials and env or files)"
            )));
        }
        let target = if file {
            &mut self.files
        } else {
            &mut self.vars
        };
        target.insert(name.to_owned(), value);
        Ok(())
    }
}

fn expand_credentials(req: &Request) -> Result<Credentials> {
    let mut c = Credentials {
        vars: req.env.clone(),
        ..Credentials::default()
    };
    for (name, value) in &req.files {
        if c.vars.contains_key(name) {
            return Err(Error::other(format!(
                "variable {name} is set in both env and files"
            )));
        }
        c.files.insert(name.clone(), value.clone());
    }
    for entry in &req.credentials {
        let Some((kind, path)) = entry.split_once(':').filter(|(_, p)| !p.is_empty()) else {
            return Err(Error::other(format!(
                "credentials entry {entry:?}: use aws:<path> or gcp:<path>"
            )));
        };
        refs::valid_path(path).map_err(|e| e.context(format!("credentials entry {entry:?}")))?;
        let placeholder = |field: &str| format!("{{{{{}}}}}", Ref::dynamic(path, field));
        match kind {
            "aws" => {
                for (name, field) in [
                    ("AWS_ACCESS_KEY_ID", "access_key"),
                    ("AWS_SECRET_ACCESS_KEY", "secret_key"),
                    ("AWS_SESSION_TOKEN", "session_token"),
                ] {
                    c.set(false, name, placeholder(field))?;
                }
                c.optional.insert("AWS_SESSION_TOKEN".into());
                c.drop.push("AWS_");
            }
            "gcp" => {
                c.set(
                    true,
                    "CLOUDSDK_AUTH_ACCESS_TOKEN_FILE",
                    placeholder("token"),
                )?;
                c.set(false, "GOOGLE_OAUTH_ACCESS_TOKEN", placeholder("token"))?;
                c.drop.extend([
                    "CLOUDSDK_AUTH_",
                    "GOOGLE_OAUTH_ACCESS_TOKEN",
                    "GOOGLE_APPLICATION_CREDENTIALS",
                ]);
            }
            _ => {
                return Err(Error::other(format!(
                    "credentials entry {entry:?}: unknown kind {kind:?} (use aws or gcp)"
                )));
            }
        }
    }
    Ok(c)
}

/// Removes inherited variables whose names start with a prefix.
fn drop_prefixes(mut env: Vec<(String, String)>, prefixes: &[&str]) -> Vec<(String, String)> {
    env.retain(|(name, _)| {
        let upper = name.to_ascii_uppercase();
        !prefixes.iter().any(|p| upper.starts_with(p))
    });
    env
}

/// Whether a variable belongs to the vault or to Keyholder itself.
pub fn is_reserved(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["BAO_", "VAULT_", "KEYHOLDER_"]
        .iter()
        .any(|p| upper.starts_with(p))
}

/// Removes the vault token and configuration from the inherited environment.
/// `None` starts from this process's environment.
pub fn filter_env(base: Option<Vec<(String, String)>>) -> Vec<(String, String)> {
    let base = base.unwrap_or_else(|| {
        std::env::vars_os()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect()
    });
    base.into_iter()
        .filter(|(name, _)| !is_reserved(name))
        .collect()
}

/// Replaces each `{{file:VAR}}` with the path of VAR's temporary file. An
/// unknown VAR is an error: nothing passes through as text.
fn expand_file_paths(s: &str, paths: &BTreeMap<String, String>) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for caps in FILE_PLACEHOLDER_RE.captures_iter(s) {
        let Some(whole) = caps.get(0) else { continue };
        let name = &caps[1];
        let Some(path) = paths.get(name) else {
            return Err(Error::other(format!(
                "{{{{file:{name}}}}}: no such entry in files"
            )));
        };
        out.push_str(&s[last..whole.start()]);
        out.push_str(path);
        last = whole.end();
    }
    out.push_str(&s[last..]);
    Ok(out)
}

/// Finds a command by name in a `PATH`-style list, the way a shell would,
/// without one.
pub fn look_path(name: &str, search: &std::ffi::OsStr) -> Option<PathBuf> {
    // On Windows a command is found through the extensions in PATHEXT.
    let extensions: Vec<String> = if cfg!(windows) {
        let list = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        std::iter::once(String::new())
            .chain(list.split(';').filter(|e| !e.is_empty()).map(str::to_owned))
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(search)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |ext| dir.join(format!("{name}{ext}")))
        })
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        // A file without an extension is not something Windows can start.
        path.extension().is_some()
    }
}

mod agent;
mod pty;

#[cfg(test)]
mod tests;
