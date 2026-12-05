//! What every tutorial is written with: a context that runs real commands,
//! records what a reader would see, and holds the servers of the run.
//!
//! A case file in `out/` reads like a terminal: a title, then for each
//! command a `$ ` line, its output, an optional `--- stderr` part and the
//! exit code. Notes are the narrator's lines in between.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::echo::Echo;
use crate::normalize::normalize;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The address of the vault of a run and of the echo API.
pub const VAULT_PORT: u16 = 18200;
pub const ECHO_PORT: u16 = 18080;
/// The dev server's root token: fake, local, in memory.
pub const DEV_ROOT_TOKEN: &str = "root-dev";

const STARTUP_TRIES: u32 = 50;
const STARTUP_PAUSE: Duration = Duration::from_millis(200);

/// One tutorial: its settings, what to prepare, and its cases in order.
pub struct Tutorial {
    pub name: &'static str,
    pub about: &'static str,
    /// Programs it runs besides `bao`, `keyholder-mcp` and `khcall`.
    pub needs: &'static [&'static str],
    /// Variables every command of the tutorial sees.
    pub env: &'static [(&'static str, &'static str)],
    /// A Dockerfile, when the tutorial needs a machine of its own: accounts
    /// with passwords, an SSH server, sudo. The cases then run inside a
    /// container of that image, as its unprivileged user.
    pub image: Option<&'static str>,
    /// Whether a dev server (in memory) is started before `setup`.
    pub dev_vault: bool,
    /// Runs before the vault starts, for example to give it a plugin.
    pub prepare: Option<fn(&mut Ctx) -> Result<()>>,
    pub setup: fn(&mut Ctx) -> Result<()>,
    pub cases: &'static [Case],
}

pub struct Case {
    /// Also the name of the case file, for example `01-store`.
    pub id: &'static str,
    pub run: fn(&mut Ctx) -> Result<()>,
}

/// What a command left behind, before any normalization.
#[derive(Debug, Default, Clone)]
pub struct Captured {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

/// A command to run: a program, its arguments and how its environment
/// differs from the tutorial's.
#[derive(Debug, Clone)]
pub struct Cmd {
    program: String,
    args: Vec<String>,
    set: Vec<(String, OsString)>,
    unset: Vec<String>,
    stdin: Option<Vec<u8>>,
    /// Sends stdout to a file, as `> file` would.
    stdout_to: Option<PathBuf>,
    /// Throws stdout away, as `>/dev/null` would.
    discard_stdout: bool,
    /// Ends the output with a new line and reports success, as a following
    /// `echo` would.
    then_echo: bool,
}

impl Cmd {
    pub fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            set: Vec::new(),
            unset: Vec::new(),
            stdin: None,
            stdout_to: None,
            discard_stdout: false,
            then_echo: false,
        }
    }

    pub fn env(mut self, name: &str, value: impl Into<OsString>) -> Self {
        self.set.push((name.to_owned(), value.into()));
        self
    }

    pub fn env_remove(mut self, name: &str) -> Self {
        self.unset.push(name.to_owned());
        self
    }

    pub fn stdin(mut self, text: &str) -> Self {
        self.stdin = Some(text.as_bytes().to_vec());
        self
    }

    pub fn stdout_to(mut self, path: &Path) -> Self {
        self.stdout_to = Some(path.to_owned());
        self
    }

    pub fn discard_stdout(mut self) -> Self {
        self.discard_stdout = true;
        self
    }

    pub fn then_echo(mut self) -> Self {
        self.then_echo = true;
        self
    }
}

/// The state of one tutorial run.
pub struct Ctx {
    /// The repository root: every path in the records is relative to it.
    pub root: PathBuf,
    work: tempfile::TempDir,
    out: PathBuf,
    env: BTreeMap<OsString, OsString>,
    /// The token `admin` commands use: the human outside the chat.
    pub root_token: String,
    /// Extra arguments for the dev server.
    pub vault_args: Vec<String>,
    case: String,
    children: Vec<Option<Child>>,
    echo: Option<Echo>,
    /// The last recorded command, as it really answered.
    pub last: Captured,
    /// The handle of a server the tutorial itself started and may restart.
    pub service: Option<usize>,
    /// Containers of this run, removed at the end.
    containers: Vec<String>,
}

impl Ctx {
    /// A context for `tutorial`: an empty work directory and an environment
    /// that does not depend on the host's proxy or cloud settings.
    pub fn new(root: &Path, tutorial: &Tutorial, bin_dir: &Path) -> Result<Self> {
        let work = tempfile::Builder::new().prefix("kh-tutorial-").tempdir()?;
        let mut env: BTreeMap<OsString, OsString> = std::env::vars_os()
            .filter(|(name, _)| !host_only(&name.to_string_lossy()))
            .collect();
        let mut path = vec![bin_dir.to_owned()];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        env.insert("PATH".into(), std::env::join_paths(path)?);
        env.insert(
            "BAO_ADDR".into(),
            format!("http://127.0.0.1:{VAULT_PORT}").into(),
        );
        // The chat client gives its MCP servers and hooks the project
        // directory, and a /kh line finds its session by it. A directory of
        // this run's own keeps the tutorial apart from any real session.
        env.insert("CLAUDE_PROJECT_DIR".into(), work.path().into());
        for (name, value) in tutorial.env {
            env.insert((*name).into(), (*value).into());
        }
        Ok(Self {
            root: root.to_owned(),
            out: out_dir(root, tutorial),
            work,
            env,
            root_token: DEV_ROOT_TOKEN.to_owned(),
            vault_args: Vec::new(),
            case: String::new(),
            children: Vec::new(),
            echo: None,
            last: Captured::default(),
            service: None,
            containers: Vec::new(),
        })
    }

    /// The run's own directory, removed at the end.
    pub fn work(&self) -> &Path {
        self.work.path()
    }

    /// Sets a variable for every command from here on.
    pub fn set_env(&mut self, name: &str, value: impl Into<OsString>) {
        self.env.insert(name.into(), value.into());
    }

    /// Removes a variable for every command from here on.
    pub fn unset_env(&mut self, name: &str) {
        self.env.remove(std::ffi::OsStr::new(name));
    }

    pub(crate) fn begin_case(&mut self, id: &str) {
        id.clone_into(&mut self.case);
    }

    fn case_file(&self) -> PathBuf {
        self.out.join(format!("{}.txt", self.case))
    }

    fn append(&self, text: &str) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(self.case_file())?;
        file.write_all(text.as_bytes())?;
        Ok(())
    }

    /// Starts the case file with its title.
    pub fn step(&mut self, title: &str) -> Result<()> {
        std::fs::create_dir_all(&self.out)?;
        std::fs::write(self.case_file(), format!("# {title}\n"))?;
        Ok(())
    }

    /// A line of explanation, or a result the tutorial computed.
    pub fn note(&mut self, text: &str) -> Result<()> {
        self.append(&format!("\n{text}\n"))
    }

    /// Runs a command without recording it.
    pub fn run(&self, cmd: &Cmd) -> Result<Captured> {
        let mut command = Command::new(&cmd.program);
        command
            .args(&cmd.args)
            .current_dir(&self.root)
            .env_clear()
            .envs(&self.env)
            .envs(cmd.set.iter().map(|(name, value)| (name, value)));
        for name in &cmd.unset {
            command.env_remove(name);
        }
        command
            .stdin(if cmd.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| format!("start {}: {e}", cmd.program))?;
        if let (Some(input), Some(mut stdin)) = (&cmd.stdin, child.stdin.take()) {
            // A program that does not read its input closes the pipe.
            let _ = stdin.write_all(input);
        }
        let output = child.wait_with_output()?;
        let mut captured = Captured {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            code: exit_code(output.status),
        };
        if let Some(path) = &cmd.stdout_to {
            std::fs::write(path, &output.stdout)?;
            captured.stdout.clear();
        }
        if cmd.discard_stdout {
            captured.stdout.clear();
        }
        if cmd.then_echo {
            captured.stdout.push('\n');
            captured.code = 0;
        }
        Ok(captured)
    }

    /// Runs a command that has to work, and returns what it printed without
    /// the final line end. Used to prepare a case, never recorded.
    pub fn quiet(&self, cmd: &Cmd) -> Result<String> {
        let done = self.run(cmd)?;
        if done.code != 0 {
            return Err(format!(
                "{} {} exited with {}: {}",
                cmd.program,
                cmd.args.join(" "),
                done.code,
                done.stderr.trim()
            )
            .into());
        }
        Ok(done.stdout.trim_end_matches('\n').to_owned())
    }

    /// Runs a command and records it under `display`, which is what the
    /// reader would type: a token or a password appears there by its name.
    pub fn show_as(&mut self, display: &str, cmd: &Cmd) -> Result<()> {
        let done = self.run(cmd)?;
        let mut text = format!("\n$ {display}\n{}", normalize(&done.stdout));
        // Output that does not end its last line (a prompt, a bare value)
        // gets a line end here, so the next part starts on its own line.
        let end_line = |text: &mut String| {
            if !text.ends_with('\n') {
                text.push('\n');
            }
        };
        if !done.stderr.is_empty() {
            end_line(&mut text);
            let _ = write!(text, "--- stderr\n{}", normalize(&done.stderr));
        }
        end_line(&mut text);
        let _ = writeln!(text, "exit_code={}", done.code);
        self.append(&text)?;
        self.last = done;
        Ok(())
    }

    /// Runs a command and records it as typed.
    pub fn show(&mut self, argv: &[&str]) -> Result<()> {
        let Some((program, args)) = argv.split_first() else {
            return Err("show needs a command".into());
        };
        self.show_as(&argv.join(" "), &Cmd::new(program, args))
    }

    /// `bao` with the administrator's token: the human running bao outside
    /// the chat.
    pub fn admin(&self, args: &[&str]) -> Cmd {
        Cmd::new("bao", args).env("BAO_TOKEN", &self.root_token)
    }

    /// Records a `bao` command of the administrator.
    pub fn show_admin(&mut self, args: &[&str]) -> Result<()> {
        let cmd = self.admin(args);
        self.show_as(&format!("bao {}", args.join(" ")), &cmd)
    }

    /// A wrapped, single-use token with one policy.
    pub fn wrapped_token(&self, policy: &str, ttl: &str) -> Result<String> {
        self.wrapped_token_with(&[policy], ttl)
    }

    pub fn wrapped_token_with(&self, policies: &[&str], ttl: &str) -> Result<String> {
        let mut args = vec!["token".to_owned(), "create".to_owned()];
        args.extend(policies.iter().map(|p| format!("-policy={p}")));
        args.extend([
            format!("-ttl={ttl}"),
            format!("-explicit-max-ttl={ttl}"),
            "-wrap-ttl=5m".to_owned(),
            "-field=wrapping_token".to_owned(),
        ]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.quiet(&self.admin(&args))
    }

    /// `khcall` with a wrapped token in its environment.
    pub fn khcall(wrapped: &str, calls: &[&str]) -> Cmd {
        Cmd::new("khcall", calls).env("BAO_WRAPPING_TOKEN", wrapped)
    }

    /// One MCP session with a fresh wrapped token. The record shows the
    /// token as `<wrapped token>`.
    pub fn session(&mut self, policy: &str, ttl: &str, calls: &[&str]) -> Result<()> {
        self.session_with(&[policy], ttl, &[], calls)
    }

    /// Like `session`, with several policies and variables for that session
    /// only.
    pub fn session_with(
        &mut self,
        policies: &[&str],
        ttl: &str,
        env: &[(&str, &str)],
        calls: &[&str],
    ) -> Result<()> {
        let wrapped = self.wrapped_token_with(policies, ttl)?;
        let mut cmd = Self::khcall(&wrapped, calls);
        for (name, value) in env {
            cmd = cmd.env(name, *value);
        }
        self.show_as(
            &format!("BAO_WRAPPING_TOKEN=<wrapped token> khcall {}", quote(calls)),
            &cmd,
        )
    }

    /// Starts the echo API.
    pub fn echo_server(&mut self) -> Result<()> {
        self.echo = Some(
            Echo::start(ECHO_PORT)
                .map_err(|e| format!("echo server on 127.0.0.1:{ECHO_PORT}: {e}"))?,
        );
        Ok(())
    }

    /// Starts the echo API over TLS, with a certificate of its own that
    /// every command of the run trusts: Go programs through SSL_CERT_FILE,
    /// gcloud through its custom CA setting.
    pub fn tls_echo_server(&mut self, port: u16) -> Result<()> {
        let (echo, pem) =
            Echo::start_tls(port).map_err(|e| format!("TLS echo on 127.0.0.1:{port}: {e}"))?;
        let ca = self.work().join("echo-ca.pem");
        std::fs::write(&ca, pem)?;
        self.set_env("SSL_CERT_FILE", &ca);
        self.set_env("CLOUDSDK_CORE_CUSTOM_CA_CERTS_FILE", &ca);
        self.echo = Some(echo);
        Ok(())
    }

    /// Whether the echo API received exactly this Authorization header.
    pub fn server_saw(&self, header: &str) -> &'static str {
        match &self.echo {
            Some(echo) if echo.last_authorization() == header => "yes",
            _ => "no",
        }
    }

    /// The Authorization header the echo API received last.
    pub fn api_received(&self) -> String {
        self.echo
            .as_ref()
            .map(Echo::last_authorization)
            .unwrap_or_default()
    }

    /// Starts a program that keeps running, with its output in a log file of
    /// the work directory. Returns a handle for `stop`.
    pub fn spawn(&mut self, cmd: &Cmd, log: &str) -> Result<usize> {
        let log_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.work().join(log))?;
        let mut command = Command::new(&cmd.program);
        command
            .args(&cmd.args)
            .current_dir(&self.root)
            .env_clear()
            .envs(&self.env)
            .envs(cmd.set.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(log_file.try_clone()?)
            .stderr(log_file);
        let child = command
            .spawn()
            .map_err(|e| format!("start {}: {e}", cmd.program))?;
        self.children.push(Some(child));
        Ok(self.children.len() - 1)
    }

    /// Stops a program started with `spawn` and waits for it.
    pub fn stop(&mut self, handle: usize) {
        if let Some(mut child) = self.children.get_mut(handle).and_then(Option::take) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Starts a container that lives as long as the tutorial. `options`
    /// go to `docker run` before the image.
    pub fn container(&mut self, image: &str, options: &[&str]) -> Result<()> {
        let name = format!(
            "kh-tutorial-{}-{}",
            std::process::id(),
            self.containers.len()
        );
        let mut args = vec!["run", "--detach", "--rm", "--name", &name];
        args.extend(options);
        args.push(image);
        self.quiet(&Cmd::new("docker", &args))?;
        self.containers.push(name);
        Ok(())
    }

    /// Starts a fresh dev server and waits until it answers.
    pub fn start_dev_vault(&mut self) -> Result<()> {
        let mut args = vec![
            "server".to_owned(),
            "-dev".to_owned(),
            format!("-dev-root-token-id={DEV_ROOT_TOKEN}"),
            format!("-dev-listen-address=127.0.0.1:{VAULT_PORT}"),
        ];
        args.extend(self.vault_args.iter().cloned());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.spawn(&Cmd::new("bao", &args), "bao.log")?;
        let status = self.admin(&["status"]);
        self.wait_for("the OpenBao dev server", "bao.log", |ctx| {
            ctx.run(&status).is_ok_and(|done| done.code == 0)
        })
    }

    /// Tries `ready` until it holds, or gives up with the log's content.
    pub fn wait_for(&self, what: &str, log: &str, ready: impl Fn(&Self) -> bool) -> Result<()> {
        for _ in 0..STARTUP_TRIES {
            if ready(self) {
                return Ok(());
            }
            std::thread::sleep(STARTUP_PAUSE);
        }
        let log = std::fs::read_to_string(self.work().join(log)).unwrap_or_default();
        Err(format!("{what} did not start\n{log}").into())
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        for handle in 0..self.children.len() {
            self.stop(handle);
        }
        for name in &self.containers {
            let _ = Command::new("docker")
                .args(["rm", "--force", name])
                .output();
        }
    }
}

/// Where the case files go: `demo/tutorials/<name>/out`, or the directory
/// the container run was given.
pub fn out_dir(root: &Path, tutorial: &Tutorial) -> PathBuf {
    std::env::var_os(ENV_OUT_DIR)
        .filter(|dir| !dir.is_empty())
        .map_or_else(
            || root.join("demo/tutorials").join(tutorial.name).join("out"),
            PathBuf::from,
        )
}

/// Set for the run inside a tutorial's container.
pub const ENV_IN_CONTAINER: &str = "KH_IN_CONTAINER";
pub const ENV_OUT_DIR: &str = "KH_OUT_DIR";

/// Variables of the host that would change a record: proxies (everything
/// here is local), cloud credentials or settings (the cloud tutorial gives
/// the commands only what Keyholder injects), and any vault or Keyholder
/// setting of the developer's own shell.
fn host_only(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "HTTP_PROXY" | "HTTPS_PROXY" | "NO_PROXY" | "ALL_PROXY"
    ) || [
        "AWS_",
        "CLOUDSDK_",
        "GOOGLE_",
        "BAO_",
        "VAULT_",
        "KEYHOLDER_",
    ]
    .iter()
    .any(|prefix| upper.starts_with(prefix))
}

/// The exit code a shell would report: 128 plus the signal number when a
/// signal ended the process.
fn exit_code(status: std::process::ExitStatus) -> i32 {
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

/// Arguments the way a reader would type them: one with a space, a brace, a
/// quote or a star goes between single quotes.
pub fn quote(args: &[&str]) -> String {
    args.iter()
        .map(|arg| {
            if arg
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '{' | '"' | '\'' | '*'))
            {
                format!("'{arg}'")
            } else {
                (*arg).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_what_a_shell_would_split_or_expand() {
        assert_eq!(
            quote(&[
                "keyholder_list",
                "+typed=/kh a b",
                r#"{"command":"curl"}"#,
                "+wait=5s"
            ]),
            r#"keyholder_list '+typed=/kh a b' '{"command":"curl"}' +wait=5s"#
        );
    }

    #[test]
    fn host_proxies_and_cloud_settings_stay_out() {
        for name in [
            "https_proxy",
            "NO_PROXY",
            "AWS_PROFILE",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "BAO_TOKEN",
            "VAULT_ADDR",
            "KEYHOLDER_ALLOW",
        ] {
            assert!(host_only(name), "{name}");
        }
        for name in ["PATH", "HOME", "LANG", "KH_AWS_PLUGIN"] {
            assert!(!host_only(name), "{name}");
        }
    }
}
