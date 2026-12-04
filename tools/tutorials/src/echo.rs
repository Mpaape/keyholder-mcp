//! A local HTTP server that says which Authorization header it received, so
//! a tutorial can show both sides of a request: what the API got and what
//! the agent read back.
//!
//! It can also speak TLS, for clients that only call a local host over
//! HTTPS (gh does, for a GitHub Enterprise host), and it answers the paths
//! of GitHub's and Google's APIs with the JSON their command-line tools
//! expect, carrying the same sentence.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// The running server. Dropping it frees the port.
pub struct Echo {
    port: u16,
    seen: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Echo {
    /// Listens on 127.0.0.1:<port> and answers every request.
    pub fn start(port: u16) -> std::io::Result<Self> {
        Self::serve(port, None)
    }

    /// The same over TLS, with a certificate for 127.0.0.1 made here.
    /// Returns the server and the certificate, in PEM, for the clients to
    /// trust.
    pub fn start_tls(port: u16) -> Result<(Self, String), String> {
        let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
        let params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_owned()])
            .map_err(|e| e.to_string())?;
        let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert.der().to_vec())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            )
            .map_err(|e| e.to_string())?;
        let echo = Self::serve(port, Some(Arc::new(config))).map_err(|e| e.to_string())?;
        Ok((echo, cert.pem()))
    }

    fn serve(port: u16, tls: Option<Arc<ServerConfig>>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let seen = Arc::new(Mutex::new(String::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopping) = (Arc::clone(&seen), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stopping.load(Ordering::SeqCst) {
                    break;
                }
                // One request at a time is all a tutorial needs.
                let _ = match &tls {
                    None => answer(stream, &shared),
                    Some(config) => rustls::ServerConnection::new(Arc::clone(config))
                        .map_err(std::io::Error::other)
                        .and_then(|conn| answer(rustls::StreamOwned::new(conn, stream), &shared)),
                };
            }
        });
        Ok(Self {
            port,
            seen,
            stop,
            thread: Some(thread),
        })
    }

    /// The Authorization header of the last request, empty if it had none.
    pub fn last_authorization(&self) -> String {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The thread is waiting for a connection: give it one, so it sees
        // the flag and closes the listener.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn answer(mut stream: impl Read + Write, seen: &Mutex<String>) -> std::io::Result<()> {
    let (authorization, path) = {
        let mut authorization = String::new();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        // The request line, then headers up to the empty line.
        reader.read_line(&mut line)?;
        let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 || line.trim_end().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("authorization")
            {
                authorization = value.trim().to_owned();
            }
        }
        (authorization, path)
    };
    if let Ok(mut last) = seen.lock() {
        last.clone_from(&authorization);
    }
    let said = format!("api says: hello, caller with header Authorization: {authorization}");
    let quoted = serde_json::Value::String(said.clone());
    let (kind, extra, body) = if path.starts_with("/api/graphql") {
        (
            "application/json",
            "X-Oauth-Scopes: repo, read:org\r\n",
            "{\"data\":{\"viewer\":{\"login\":\"ana\"}}}\n".to_owned(),
        )
    } else if path.starts_with("/api/v3") {
        // GitHub: the user, as gh reads it, and the scopes header gh
        // auth status looks for.
        (
            "application/json",
            "X-Oauth-Scopes: repo, read:org\r\n",
            format!("{{\"login\":\"ana\",\"name\":{quoted}}}\n"),
        )
    } else if path.starts_with("/v1/projects") {
        // Google Cloud Resource Manager: one project, named by the sentence.
        (
            "application/json",
            "",
            format!(
                "{{\"projects\":[{{\"projectId\":\"my-project\",\"name\":{quoted},\"lifecycleState\":\"ACTIVE\"}}]}}\n"
            ),
        )
    } else {
        ("text/plain", "", format!("{said}\n"))
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn says_what_it_received() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let echo = Echo::start(port).unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nauthorization: Bearer tok-fake\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(
            response
                .ends_with("api says: hello, caller with header Authorization: Bearer tok-fake\n"),
            "{response}"
        );
        assert_eq!(echo.last_authorization(), "Bearer tok-fake");
        // Once dropped, the port is free for the next tutorial.
        drop(echo);
        Echo::start(port).unwrap();
    }
}
