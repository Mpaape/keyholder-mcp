//! The local door through which a value typed in the chat reaches the
//! session without passing through the model.
//!
//! The MCP server listens on a Unix socket only its own user can reach.
//! `keyholder-mcp stash`, run by the chat client's prompt hook, connects,
//! hands the value over and gets back its `kh://` reference. Server and hook
//! find each other by the project directory the chat client gives to both.
//!
//! Unix only (Linux, macOS, WSL). Elsewhere the server opens no door and
//! `stash` says so.

use std::path::{Path, PathBuf};

/// A short, stable name for a project directory. It only tells projects
/// apart in a directory that is already private to the user.
pub fn project_key(dir: &Path) -> String {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    // FNV-1a, 64 bits.
    let hash = dir
        .to_string_lossy()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

/// The project a process belongs to: the directory the chat client started
/// in, which it exports to its MCP servers and hooks, or else the current one.
pub fn project_dir() -> PathBuf {
    std::env::var_os("CLAUDE_PROJECT_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(unix)]
pub use unix::{Inbox, deliver};

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{UnixListener, UnixStream};

    use super::project_key;
    use crate::bao::Store;
    use crate::clock::{self, log};
    use crate::error::{Error, Kind, Result};

    /// The longest request accepted, value included.
    const MAX_REQUEST: u64 = 64 * 1024;
    const IO_TIMEOUT: Duration = Duration::from_secs(10);

    /// The directory of the sockets: the user's runtime directory when the
    /// system has one, otherwise a directory of the user's own under the
    /// temporary one. Mode 0700, owned by this user, or it is not used.
    fn socket_dir() -> io::Result<PathBuf> {
        // SAFETY: geteuid has no preconditions and cannot fail.
        let uid = unsafe { libc::geteuid() };
        let dir = match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
            Some(runtime) => PathBuf::from(runtime).join("keyholder-mcp"),
            None => std::env::temp_dir().join(format!("kh-{uid}")),
        };
        if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        // Whoever created it, it must be a real directory of ours that no one
        // else can enter: a socket in a shared directory could be an impostor's.
        let meta = std::fs::symlink_metadata(&dir)?;
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("{} is not a private directory of this user", dir.display()),
            ));
        }
        Ok(dir)
    }

    fn same_user(stream: &UnixStream) -> bool {
        // SAFETY: geteuid has no preconditions and cannot fail.
        let uid = unsafe { libc::geteuid() };
        stream.peer_cred().is_ok_and(|cred| cred.uid() == uid)
    }

    /// The server's side: accepts values for as long as it lives and removes
    /// its socket when dropped.
    pub struct Inbox {
        path: PathBuf,
        task: tokio::task::JoinHandle<()>,
    }

    impl Inbox {
        /// Starts listening for the project in `dir`.
        pub fn open(store: Arc<Store>, ttl: Duration, dir: &Path) -> io::Result<Self> {
            let sockets = socket_dir()?;
            let key = project_key(dir);
            sweep(&sockets, &key);
            let path = sockets.join(format!("{key}-{}.sock", std::process::id()));
            // A socket left by an earlier process that had this pid.
            let _ = std::fs::remove_file(&path);
            let listener = UnixListener::bind(&path)?;
            // The directory already keeps other users out; the socket says so too.
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            let task = tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let store = Arc::clone(&store);
                    tokio::spawn(async move {
                        // A slow or silent peer does not hold a connection open.
                        let _ =
                            tokio::time::timeout(IO_TIMEOUT, receive(stream, &store, ttl)).await;
                    });
                }
            });
            Ok(Self { path, task })
        }
    }

    /// Removes the sockets of this project that nobody listens on any more:
    /// a server that was killed could not remove its own.
    fn sweep(sockets: &Path, key: &str) {
        let prefix = format!("{key}-");
        for path in std::fs::read_dir(sockets)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
        {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let refused = |e: io::Error| e.kind() == io::ErrorKind::ConnectionRefused;
            if name.starts_with(&prefix)
                && name.ends_with(".sock")
                && std::os::unix::net::UnixStream::connect(&path).is_err_and(refused)
            {
                let _ = std::fs::remove_file(&path); // best effort: the client skips it anyway
            }
        }
    }

    impl Drop for Inbox {
        fn drop(&mut self) {
            self.task.abort();
            let _ = std::fs::remove_file(&self.path); // best effort: a stale socket is skipped by the client
        }
    }

    /// One connection: a JSON line with the value in, a JSON line with the
    /// reference (or the error) out.
    async fn receive(stream: UnixStream, store: &Store, ttl: Duration) {
        if !same_user(&stream) {
            return;
        }
        let (read, mut write) = stream.into_split();
        let mut line = String::new();
        let mut reader = tokio::io::AsyncReadExt::take(BufReader::new(read), MAX_REQUEST);
        let reply = match reader.read_line(&mut line).await {
            Ok(n) if n > 0 && line.ends_with('\n') => keep(&line, store, ttl).await,
            _ => Err(Error::other(
                "the value is too long or the request was cut short",
            )),
        };
        let reply = match reply {
            Ok(reference) => json!({ "ref": reference, "ttl": clock::human(ttl) }),
            Err(e) => json!({ "error": e.to_string() }),
        };
        let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
    }

    async fn keep(line: &str, store: &Store, ttl: Duration) -> Result<String> {
        let request: Value =
            serde_json::from_str(line).map_err(|_| Error::other("malformed request"))?;
        let secret = request["secret"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::other("nothing to keep"))?;
        let reference = store.stash(secret, ttl).await?.to_string();
        // Audit: the reference and its lifetime. Never the value.
        log(format!(
            "audit stash ref={reference} ttl={}",
            clock::human(ttl)
        ));
        Ok(reference)
    }

    /// What a server answered: the reference and how long it lasts.
    #[derive(Debug, PartialEq, Eq)]
    pub struct Kept {
        pub reference: String,
        pub ttl: String,
    }

    /// The client's side: hands the value to every Keyholder session of the
    /// project in `dir` (usually one) and returns what each answered. When
    /// none is found it keeps looking for `wait`: the chat client may still be
    /// starting the server.
    pub async fn deliver(dir: &Path, secret: &str, wait: Duration) -> Result<Vec<Kept>> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            match deliver_once(dir, secret).await {
                Err(e) if e.is(Kind::NotFound) && tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                done => return done,
            }
        }
    }

    fn no_session() -> Error {
        Error::new(
            Kind::NotFound,
            "no Keyholder session is open for this project; start the agent with the keyholder MCP server and a valid token first",
        )
    }

    async fn deliver_once(dir: &Path, secret: &str) -> Result<Vec<Kept>> {
        let sockets = socket_dir().map_err(|e| Error::other(format!("socket directory: {e}")))?;
        let prefix = format!("{}-", project_key(dir));
        let mut kept = Vec::new();
        let mut failure = None;
        let entries = std::fs::read_dir(&sockets)
            .map_err(|e| Error::other(format!("socket directory: {e}")))?;
        for path in entries.flatten().map(|e| e.path()) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !name.starts_with(&prefix) || !name.ends_with(".sock") {
                continue;
            }
            match tokio::time::timeout(IO_TIMEOUT, hand_over(&path, secret)).await {
                Ok(Ok(k)) => kept.push(k),
                Ok(Err(e)) => failure = Some(e),
                Err(_) => {
                    failure = Some(Error::other("the Keyholder session did not answer in time"))
                }
            }
        }
        match (kept.is_empty(), failure) {
            (false, _) => Ok(kept),
            (true, Some(e)) => Err(e),
            (true, None) => Err(no_session()),
        }
    }

    async fn hand_over(path: &Path, secret: &str) -> Result<Kept> {
        let stream = match UnixStream::connect(path).await {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                let _ = std::fs::remove_file(path); // a stale socket
                return Err(Error::other(
                    "no Keyholder session is open for this project",
                ));
            }
            Err(e) => {
                return Err(Error::other(format!(
                    "connect to the Keyholder session: {e}"
                )));
            }
        };
        if !same_user(&stream) {
            return Err(Error::other(
                "the socket belongs to another user; nothing was sent",
            ));
        }
        let (read, mut write) = stream.into_split();
        let io = |e: io::Error| Error::other(format!("talk to the Keyholder session: {e}"));
        write
            .write_all(format!("{}\n", json!({ "secret": secret })).as_bytes())
            .await
            .map_err(io)?;
        let mut line = String::new();
        BufReader::new(read)
            .read_line(&mut line)
            .await
            .map_err(io)?;
        let reply: Value = serde_json::from_str(&line)
            .map_err(|_| Error::other("the Keyholder session closed without an answer"))?;
        match (reply["ref"].as_str(), reply["error"].as_str()) {
            (Some(reference), _) => Ok(Kept {
                reference: reference.to_owned(),
                ttl: reply["ttl"].as_str().unwrap_or_default().to_owned(),
            }),
            (None, Some(error)) => Err(Error::other(error)),
            (None, None) => Err(Error::other("the Keyholder session gave no reference")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_keys_are_stable_and_distinct() {
        let a = project_key(Path::new("/nonexistent/project-a"));
        assert_eq!(a.len(), 16);
        assert_eq!(a, project_key(Path::new("/nonexistent/project-a")));
        assert_ne!(a, project_key(Path::new("/nonexistent/project-b")));
    }
}
