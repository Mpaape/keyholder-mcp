//! Keyholder MCP lets AI agents use credentials stored in OpenBao without
//! ever seeing their values.
//!
//! - [`refs`]: references and `{{...}}` placeholders
//! - [`bao`]: the session with OpenBao
//! - [`runner`]: runs an allowed command with the values resolved at
//!   execution time and masked in the output
//! - [`mask`]: hides known values in text
//! - [`server`]: the MCP tools
//! - [`exec`]: launches a service with secrets in its environment
//! - [`stash`] and [`inbox`]: a value typed in the chat (`/kh`) reaches the
//!   session without passing through the model

// No panic on a request path: these are errors outside tests, and an
// exception has to say why it holds for every input.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo
    )
)]

pub mod bao;
pub mod clock;
pub mod config;
pub mod error;
pub mod exec;
pub mod inbox;
pub mod mask;
pub mod refs;
pub mod runner;
pub mod server;
pub mod stash;

/// Compiles a pattern written in this crate. Every one is a constant that the
/// tests exercise, so whether it compiles cannot depend on any input.
#[allow(clippy::expect_used)]
pub(crate) fn pattern(re: &str) -> regex::Regex {
    regex::Regex::new(re).expect("a constant pattern of this crate")
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::PathBuf;

    /// The directory of the `kh-helper` example, the child process of the
    /// runner and exec tests. Cargo builds it for `cargo test`, in an
    /// `examples` directory above the test binary; how far above depends on
    /// the Cargo version, so every ancestor is tried.
    pub fn helper_dir() -> PathBuf {
        let exe = std::env::current_exe().expect("test binary path");
        exe.ancestors()
            .map(|dir| dir.join("examples"))
            .find(|dir| crate::runner::look_path("kh-helper", dir.as_os_str()).is_some())
            .expect("kh-helper not built; run `cargo test` without --lib")
    }
}
