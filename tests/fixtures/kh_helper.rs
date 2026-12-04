//! The child process of the runner and exec tests. A program of our own
//! behaves the same on Linux, macOS and Windows, with no shell and no system
//! command. `KH_TEST_HELPER` (or `KH_EXEC_HELPER`) picks what it does.

use std::env;
use std::process::exit;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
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
