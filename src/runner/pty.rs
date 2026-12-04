//! A command that asks on its terminal.
//!
//! Some programs read a password only from the terminal they run in, never
//! from an argument, a variable, standard input or a helper. For a run with
//! `prompts`, the command gets a terminal of its own (a pseudo-terminal),
//! and Keyholder plays the person at the keyboard: when the program's output
//! shows a question the run has an answer for, it types the answer.
//!
//! An answer that holds a value from the vault is typed only once the
//! program has turned the terminal's echo off, as programs do before reading
//! a password. Typed earlier, the terminal itself would print it back.

use std::path::Path;
use std::time::Duration;

use super::{Done, Prepared};

/// An answer for a question the program asks on its terminal.
// Where there is no such terminal the answers are parsed and never typed.
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Debug, Clone)]
pub(super) struct Prompt {
    /// A word of the question, in lower case.
    pub(super) word: String,
    pub(super) answer: String,
    /// Whether the answer holds a value from the vault.
    pub(super) sensitive: bool,
}

/// How long a program has to turn echo off after asking for a password.
#[cfg(unix)]
const ECHO_WAIT: Duration = Duration::from_secs(3);

#[cfg(unix)]
pub(super) use unix::run;

#[cfg(not(unix))]
pub(super) async fn run(
    _program: &Path,
    _p: &Prepared,
    _timeout: Duration,
    _limit: usize,
) -> std::io::Result<Done> {
    Err(std::io::Error::other(
        "prompts needs Linux, macOS or WSL: Windows has no terminal a program can be given this way",
    ))
}

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::process::Stdio;
    use std::time::Instant;

    use super::{Done, Duration, ECHO_WAIT, Path, Prepared};
    use crate::runner::kill_group;

    /// A new pseudo-terminal: the side Keyholder holds and the side the
    /// command gets as its terminal.
    fn open() -> std::io::Result<(OwnedFd, OwnedFd)> {
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: openpty fills the two descriptors it is given pointers to;
        // the name, settings and size it could also take are not asked for.
        let opened = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if opened != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: both descriptors were just opened by openpty and nothing
        // else owns them.
        let pair = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        // Lines end as the program writes them, not with a carriage return
        // added by the terminal.
        // SAFETY: termios is plain data; tcgetattr and tcsetattr read and
        // write that struct for a descriptor this function owns.
        unsafe {
            let mut settings: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(pair.1.as_raw_fd(), &mut settings) == 0 {
                settings.c_oflag &= !libc::ONLCR;
                libc::tcsetattr(pair.1.as_raw_fd(), libc::TCSANOW, &settings);
            }
        }
        Ok(pair)
    }

    /// Whether the terminal still prints back what is typed.
    fn echoes(terminal: &File) -> bool {
        // SAFETY: as above; a terminal that cannot be asked counts as
        // echoing, so nothing sensitive is typed into it.
        unsafe {
            let mut settings: libc::termios = std::mem::zeroed();
            libc::tcgetattr(terminal.as_raw_fd(), &mut settings) != 0
                || settings.c_lflag & libc::ECHO != 0
        }
    }

    /// Runs the command on a terminal of its own, answers its questions and
    /// returns what it printed. A terminal has one output: it is returned as
    /// stdout, with what the program wrote to stderr in it.
    pub(in crate::runner) async fn run(
        program: &Path,
        p: &Prepared,
        timeout: Duration,
        limit: usize,
    ) -> std::io::Result<Done> {
        let (master, slave) = open()?;
        let mut command = tokio::process::Command::new(program);
        command
            .args(&p.args)
            .env_clear()
            .envs(p.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave))
            .kill_on_drop(true);
        // SAFETY: between fork and exec only async-signal-safe calls are
        // made: setsid, so the command leads a session and a group of its
        // own, and the ioctl that makes its standard input, the
        // pseudo-terminal, the terminal of that session.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        // The parent's copies of the command's side were moved into the
        // command; dropping it here lets the read below end when the command
        // and what it started have closed theirs.
        drop(command);

        let mut terminal = File::from(master);
        let mut reader = terminal.try_clone()?;
        let (send, mut output) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            // The read fails once nobody holds the command's side: the end.
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 || send.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });

        let mut pending = p.prompts.clone();
        let mut answered: Vec<String> = Vec::new();
        let mut kept: Vec<u8> = Vec::new();
        let mut seen = String::new();
        let mut truncated = false;
        let mut timed_out = false;
        let mut refusal = None;
        let deadline = Instant::now() + timeout;
        loop {
            let chunk = tokio::select! {
                chunk = output.recv() => chunk,
                () = tokio::time::sleep_until(deadline.into()) => {
                    timed_out = true;
                    None
                }
            };
            let Some(chunk) = chunk else { break };
            let room = limit.saturating_sub(kept.len());
            kept.extend_from_slice(&chunk[..chunk.len().min(room)]);
            truncated |= chunk.len() > room;
            // Questions are looked for in what came since the last answer.
            seen.push_str(&String::from_utf8_lossy(&chunk).to_lowercase());
            if answered.iter().any(|word| seen.contains(word.as_str())) {
                // The word of an answered question is back. It is the same
                // question again only if the program is reading a password
                // once more, with echo off; any other text just mentions it.
                let asked = Instant::now();
                while echoes(&terminal) && asked.elapsed() < Duration::from_millis(300) {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                if !echoes(&terminal) {
                    refusal = Some("the program asked again: the answer was not accepted");
                    break;
                }
                seen.clear();
            }
            let Some(index) = pending.iter().position(|q| seen.contains(q.word.as_str())) else {
                continue;
            };
            let question = pending.remove(index);
            if question.sensitive {
                let asked = Instant::now();
                while echoes(&terminal) && asked.elapsed() < ECHO_WAIT {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                if echoes(&terminal) {
                    refusal = Some(
                        "the program asked for a value with its terminal still echoing; nothing was typed",
                    );
                    break;
                }
            }
            terminal.write_all(question.answer.as_bytes())?;
            terminal.write_all(b"\n")?;
            answered.push(question.word);
            seen.clear();
        }
        if timed_out || refusal.is_some() {
            kill_group(&child);
            let _ = child.start_kill();
        }
        let status = child.wait().await?;
        if let Some(why) = refusal {
            return Err(std::io::Error::other(why));
        }
        Ok(Done {
            exit_code: status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&kept).into_owned(),
            stderr: String::new(),
            truncated,
            timed_out,
        })
    }
}
