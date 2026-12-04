//! The child process of the runner and exec tests. A program of our own
//! behaves the same on Linux, macOS and Windows, with no shell and no system
//! command. `KH_TEST_HELPER` (or `KH_EXEC_HELPER`) picks what it does.

use std::env;
use std::process::exit;

fn main() {
    // Installed under the askpass helper's name, it is that helper.
    if keyholder_mcp::askpass::invoked_as_helper() {
        exit(keyholder_mcp::askpass::run());
    }
    let args: Vec<String> = env::args().skip(1).collect();
    // As a provider's command: prints the entry named by the next argument,
    // the way a password manager's command-line tool does.
    if args.first().map(String::as_str) == Some("provider") {
        match args.get(1).map(String::as_str) {
            Some("work/github") => println!("pw-fake-from-a-provider\nuser: ana"),
            Some("db") => {
                println!(r#"{{"username":"ana","password":"pw-fake-json-field","port":5432}}"#)
            }
            Some("noisy") => {
                eprintln!("pw-fake-on-stderr");
                exit(4);
            }
            _ => exit(1),
        }
        return;
    }
    match env::var("KH_EXEC_HELPER").as_deref() {
        Ok("exit3") => exit(3),
        Ok("sleep") => std::thread::sleep(std::time::Duration::from_secs(60)),
        _ => {}
    }
    match env::var("KH_TEST_HELPER").as_deref() {
        // Prints the arguments and the API_KEY variable.
        Ok("echo") => {
            println!("{}", args.join(" "));
            eprintln!("API_KEY={}", env::var("API_KEY").unwrap_or_default());
        }
        // Prints the names of the inherited variables.
        Ok("env") => env::vars().for_each(|(name, _)| println!("{name}")),
        // Prints the cloud variables and the token file it was given.
        Ok("cloud") => {
            for name in [
                "AWS_ACCESS_KEY_ID",
                "AWS_SECRET_ACCESS_KEY",
                "AWS_SESSION_TOKEN",
                "AWS_PROFILE",
                "GOOGLE_OAUTH_ACCESS_TOKEN",
            ] {
                let value = env::var(name);
                println!("{name}={}:{}", value.is_ok(), value.unwrap_or_default());
            }
            if let Ok(path) = env::var("CLOUDSDK_AUTH_ACCESS_TOKEN_FILE") {
                println!("TOKEN_FILE={}", read(&path));
                eprintln!("{path}");
            }
        }
        // Prints the file named by the first argument; is CONF_PATH the same file?
        Ok("readfile") => {
            println!("file={}", read(&args[0]));
            println!(
                "same={}",
                env::var("CONF_PATH").as_deref() == Ok(args[0].as_str())
            );
        }
        // Prints what it reads from standard input.
        Ok("stdin") => {
            let mut input = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
            print!("stdin={input}");
        }
        // Asks each argument as a question, the way ssh asks for a password:
        // through the program named by SSH_ASKPASS.
        Ok("ask") => {
            let helper = env::var("SSH_ASKPASS").unwrap_or_default();
            for question in &args {
                match std::process::Command::new(&helper).arg(question).output() {
                    Ok(out) => println!(
                        "answer={} ok={}",
                        String::from_utf8_lossy(&out.stdout).trim_end(),
                        out.status.success()
                    ),
                    Err(e) => println!("no helper: {e}"),
                }
            }
        }
        // Prints as many filler bytes as the first argument says, then the
        // second argument.
        Ok("tail") => {
            let filler: usize = args.first().and_then(|n| n.parse().ok()).unwrap_or(0);
            print!(
                "{}{}",
                "x".repeat(filler),
                args.get(1).map_or("", String::as_str)
            );
        }
        // Starts a process of its own that would outlive it, says its id,
        // and outlives any reasonable timeout itself.
        Ok("family") => {
            let child = env::current_exe()
                .and_then(|exe| {
                    std::process::Command::new(exe)
                        .env("KH_TEST_HELPER", "hang")
                        .stdout(std::process::Stdio::null())
                        .spawn()
                })
                .map(|child| child.id());
            println!("child={}", child.unwrap_or(0));
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        // Asks for a password on its terminal, the way a program does: echo
        // off, the question, one line, echo back on. With an argument it
        // asks that many times.
        #[cfg(unix)]
        Ok("getpass") => {
            use std::io::{BufRead, Write};
            let times: usize = args.first().and_then(|n| n.parse().ok()).unwrap_or(1);
            let Ok(tty) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")
            else {
                println!("no terminal");
                exit(5);
            };
            let fd = std::os::fd::AsRawFd::as_raw_fd(&tty);
            for _ in 0..times {
                // SAFETY: termios is plain data read and written for the
                // terminal this process was given.
                let saved = unsafe {
                    let mut term: libc::termios = std::mem::zeroed();
                    libc::tcgetattr(fd, &mut term);
                    let saved = term;
                    term.c_lflag &= !libc::ECHO;
                    libc::tcsetattr(fd, libc::TCSAFLUSH, &term);
                    saved
                };
                let _ = (&tty).write_all(b"Password: ");
                let mut line = String::new();
                let _ = std::io::BufReader::new(&tty).read_line(&mut line);
                // SAFETY: restores what was read above.
                unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &saved) };
                println!("\ngot={}", line.trim_end());
            }
        }
        // Asks on its terminal without turning echo off.
        #[cfg(unix)]
        Ok("echoing") => {
            use std::io::{BufRead, Write};
            if let Ok(tty) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")
            {
                let _ = (&tty).write_all(b"Password: ");
                let mut line = String::new();
                let _ = std::io::BufReader::new(&tty).read_line(&mut line);
            }
        }
        Ok("fail") => exit(3),
        Ok("big") => print!("{}", "x".repeat(1000)),
        // Writes a line and outlives any reasonable timeout.
        Ok("hang") => {
            println!("started");
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
        _ => {}
    }
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| format!("<unreadable: {e}>"))
}
