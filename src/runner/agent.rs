//! An ssh-agent that lives for one run.
//!
//! A private key in the vault reaches ssh, git, scp or rsync without ever
//! being a file: the run starts an agent of its own, hands it the keys
//! through `ssh-add -` (standard input), and gives the command the agent's
//! socket in `SSH_AUTH_SOCK`. The agent stops when the run ends.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// The agent of one run. Dropping it stops the agent.
pub(super) struct Agent {
    socket: PathBuf,
    #[cfg(unix)]
    _child: tokio::process::Child,
}

impl Agent {
    /// The value of `SSH_AUTH_SOCK` for the command.
    pub(super) fn socket(&self) -> String {
        self.socket.to_string_lossy().into_owned()
    }
}

#[cfg(unix)]
mod unix {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    use super::{Agent, Error, OsStr, Path, Result};
    use crate::runner::look_path;

    /// A Unix socket path has to fit in about 100 bytes.
    const MAX_SOCKET_PATH: usize = 100;
    const START_TRIES: u32 = 250;
    const START_PAUSE: Duration = Duration::from_millis(20);

    impl Agent {
        /// Starts an agent with its socket in `dir` and loads `keys` into it.
        /// `env` is the environment of the command, so a key with a
        /// passphrase is unlocked by the run's askpass answers.
        pub(in crate::runner) async fn start(
            dir: &Path,
            keys: &[String],
            search: &OsStr,
            env: &[(String, String)],
        ) -> Result<Self> {
            let find = |name: &str| {
                look_path(name, search)
                    .ok_or_else(|| Error::other(format!("ssh_keys needs {name} on PATH")))
            };
            let (agent, add) = (find("ssh-agent")?, find("ssh-add")?);
            let socket = dir.join("agent.sock");
            if socket.as_os_str().len() > MAX_SOCKET_PATH {
                return Err(Error::other(
                    "ssh_keys: the temporary directory's path is too long for an agent socket; set TMPDIR to a shorter one",
                ));
            }
            // -D keeps the agent in the foreground, so stopping this child
            // stops the agent.
            let mut child = Command::new(agent)
                .arg("-D")
                .arg("-a")
                .arg(&socket)
                .env_clear()
                .envs(env.iter().map(|(k, v)| (k, v)))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| Error::other(format!("ssh_keys: start ssh-agent: {e}")))?;
            let mut tries = 0;
            while !socket.exists() {
                tries += 1;
                if tries > START_TRIES || matches!(child.try_wait(), Ok(Some(_)) | Err(_)) {
                    return Err(Error::other("ssh_keys: ssh-agent did not start"));
                }
                tokio::time::sleep(START_PAUSE).await;
            }
            for (n, key) in keys.iter().enumerate() {
                load(&add, &socket, key, env)
                    .await
                    .map_err(|e| e.context(format!("ssh_keys[{n}]")))?;
            }
            Ok(Self {
                socket,
                _child: child,
            })
        }
    }

    /// Hands one key to the agent through `ssh-add -`. The error never
    /// carries what ssh-add printed: only that it refused.
    async fn load(add: &Path, socket: &Path, key: &str, env: &[(String, String)]) -> Result<()> {
        let mut child = Command::new(add)
            .arg("-")
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .env("SSH_AUTH_SOCK", socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::other(format!("start ssh-add: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            // A key file ends with a line end; a value from the vault may not.
            let _ = stdin.write_all(key.as_bytes()).await;
            if !key.ends_with('\n') {
                let _ = stdin.write_all(b"\n").await;
            }
        }
        let status = child
            .wait()
            .await
            .map_err(|e| Error::other(format!("ssh-add: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(Error::other(
                "ssh-add refused the key: it is not a private key in OpenSSH or PEM format, or its passphrase is missing (give it in askpass)",
            ))
        }
    }
}

#[cfg(not(unix))]
impl Agent {
    pub(in crate::runner) async fn start(
        _dir: &Path,
        _keys: &[String],
        _search: &OsStr,
        _env: &[(String, String)],
    ) -> Result<Self> {
        Err(Error::other(
            "ssh_keys needs Linux, macOS or WSL; on Windows give the key as a file: files plus ssh -i {{file:KEY}}",
        ))
    }
}
