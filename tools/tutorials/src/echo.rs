//! A local HTTP server that says which Authorization header it received, so
//! a tutorial can show both sides of a request: what the API got and what
//! the agent read back.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// The running server. It stops answering when the process ends.
pub struct Echo {
    seen: Arc<Mutex<String>>,
}

impl Echo {
    /// Listens on 127.0.0.1:<port> and answers every request.
    pub fn start(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let seen = Arc::new(Mutex::new(String::new()));
        let shared = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // One request at a time is all a tutorial needs.
                let _ = answer(stream, &shared);
            }
        });
        Ok(Self { seen })
    }

    /// The Authorization header of the last request, empty if it had none.
    pub fn last_authorization(&self) -> String {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }
}

fn answer(stream: TcpStream, seen: &Mutex<String>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut authorization = String::new();
    let mut line = String::new();
    // The request line, then headers up to the empty line.
    reader.read_line(&mut line)?;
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
    if let Ok(mut last) = seen.lock() {
        last.clone_from(&authorization);
    }
    let body = format!("api says: hello, caller with header Authorization: {authorization}\n");
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    }
}
