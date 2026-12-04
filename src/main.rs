//! keyholder-mcp is an MCP server (stdio) that lets AI agents use credentials
//! stored in OpenBao without ever seeing their values.
//!
//! ```text
//! keyholder-mcp                 the MCP server
//! keyholder-mcp exec ...        a service with secrets in its environment
//! keyholder-mcp stash [--hook]  hand a value to the session (/kh in the chat)
//! keyholder-mcp console         a page in the browser to sign in, keep values and issue sessions
//! keyholder-mcp --version
//! ```
//!
//! Configuration comes from environment variables: [`keyholder_mcp::config`]
//! for Keyholder's own and [`keyholder_mcp::bao::Config`] for the vault's.

use std::process::ExitCode;

use keyholder_mcp::bao::{self, TOKEN_VARS};
use keyholder_mcp::clock::log;
use keyholder_mcp::config::Config;
use keyholder_mcp::server::{Keyholder, VERSION};
use keyholder_mcp::{askpass, console, exec, stash};

const USAGE: &str = "usage: keyholder-mcp [--version]
       keyholder-mcp exec [-e NAME=TEMPLATE]... -- command [args...]
       keyholder-mcp stash [--hook]
       keyholder-mcp console [--port N] [--no-browser]

With no arguments, serves MCP over stdio. Configuration comes from the
environment: BAO_ADDR, BAO_WRAPPING_TOKEN, KEYHOLDER_SCOPE, KEYHOLDER_ALLOW.";

fn main() -> ExitCode {
    // Started by ssh, sudo or git as the askpass helper of a run: answer the
    // question and nothing else.
    if askpass::invoked_as_helper() {
        return exit_code(askpass::run());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("exec") => {}
        // A client of the running server: it needs no vault settings.
        Some("stash") => {
            return match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => exit_code(rt.block_on(stash::run(&args[1..]))),
                Err(e) => {
                    log(format!("start runtime: {e}"));
                    ExitCode::FAILURE
                }
            };
        }
        // The person's own page: it signs in on its own.
        Some("console") => {
            return match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => exit_code(rt.block_on(console::run(&args[1..]))),
                Err(e) => {
                    log(format!("start runtime: {e}"));
                    ExitCode::FAILURE
                }
            };
        }
        Some("-version" | "--version") => {
            println!("keyholder-mcp {VERSION}");
            return ExitCode::SUCCESS;
        }
        Some(_) => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }

    // Everything the vault needs is read here, and the token variables are
    // removed from this process's environment, so nothing started below it
    // inherits them.
    let vault = bao::Config::from_env();
    let cfg = Config::from_env();
    for name in TOKEN_VARS {
        // SAFETY: no other thread exists yet; the runtime starts below.
        unsafe { std::env::remove_var(name) };
    }
    let cfg = match cfg {
        Ok(cfg) => cfg,
        Err(e) => {
            log(e);
            return ExitCode::from(if args.is_empty() { 1 } else { 2 });
        }
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            log(format!("start runtime: {e}"));
            return ExitCode::FAILURE;
        }
    };
    if !args.is_empty() {
        return exit_code(runtime.block_on(exec::run(&args[1..], &cfg, &vault)));
    }
    match runtime.block_on(async { Keyholder::open(cfg, vault).await.serve().await }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(format!("MCP server: {e}"));
            ExitCode::FAILURE
        }
    }
}

/// A process exit code is one byte; anything outside it is a failure.
fn exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
