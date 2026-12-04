use std::process::Command;

use super::*;
use crate::error::Kind;

/// The `kh-helper` example plays the child process, so the exit-code tests
/// need no shell and no system command.
fn helper(mode: &str) -> Command {
    let dir = crate::testutil::helper_dir();
    let path =
        crate::runner::look_path("kh-helper", dir.as_os_str()).expect("helper_dir checked it");
    let mut c = Command::new(path);
    c.env("KH_EXEC_HELPER", mode);
    c
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn fake(r: &Ref) -> Result<String> {
    if r.path == "p/x" && r.key == "K" {
        Ok("secret-value".into())
    } else {
        Err(Error::new(Kind::NotFound, "not found"))
    }
}

fn block_on<F: Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

#[test]
fn exit_code_is_the_childs() {
    assert_eq!(exit_code(helper("none").status()), 0);
    assert_eq!(exit_code(Err(std::io::Error::other("wait failed"))), 1);
    assert_eq!(exit_code(helper("exit3").status()), 3);
}

/// A child killed by a signal yields 128 + signal number, the shell
/// convention, so a supervisor sees the same thing it would from a shell.
#[cfg(unix)]
#[test]
fn exit_code_on_signal() {
    let mut child = helper("sleep").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    forward(child.id(), libc::SIGTERM);
    assert_eq!(exit_code(child.wait()), 128 + libc::SIGTERM);
}

#[test]
fn parses_the_command_line() {
    let inv = parse_args(&strings(&[
        "-e",
        "A={{vault://p/x/K}}",
        "-e=B={{vault://p/x/K}}",
        "--",
        "./server",
        "--port",
        "8080",
    ]))
    .unwrap();
    assert_eq!(inv.specs, ["A={{vault://p/x/K}}", "B={{vault://p/x/K}}"]);
    assert_eq!(inv.command, ["./server", "--port", "8080"]);
    // Flags end at the first argument that is not one, too.
    let inv = parse_args(&strings(&["-e", "A=x", "./server", "-e", "not-ours"])).unwrap();
    assert_eq!(inv.command, ["./server", "-e", "not-ours"]);
    for bad in [
        &["./server"][..],
        &["-e", "A=x"],
        &["-e"],
        &["-h"],
        &["-x", "1", "--", "cmd"],
        &[],
    ] {
        assert_eq!(parse_args(&strings(bad)), None, "{bad:?}");
    }
}

#[test]
fn build_env_injects_and_filters() {
    let base = [
        ("HOME", "/h"),
        ("BAO_TOKEN", "t"),
        ("VAULT_ADDR", "a"),
        ("KEYHOLDER_SCOPE", "p"),
        ("API_KEY", "old"),
    ];
    let base = base
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let (mut env, used) = block_on(build_env(
        base,
        &strings(&["API_KEY=Bearer {{vault://p/x/K}}"]),
        &mut fake,
    ))
    .unwrap();
    env.sort();
    assert_eq!(
        env,
        [
            ("API_KEY".to_owned(), "Bearer secret-value".to_owned()),
            ("HOME".to_owned(), "/h".to_owned())
        ]
    );
    assert_eq!(
        used.iter().map(Ref::to_string).collect::<Vec<_>>(),
        ["vault://p/x/K"]
    );
}

#[test]
fn policy_is_checked_before_the_vault() {
    let dynamic = HashSet::from(["aws/creds/deploy".to_owned()]);
    for (reference, ok) in [
        ("vault://p/x/K", true),
        ("vault://other/x/K", false),
        ("bao://aws/creds/deploy#access_key", true),
        ("bao://aws/creds/admin#access_key", false),
        ("kh://abc23456", false),
    ] {
        let r = refs::parse(reference).unwrap();
        assert_eq!(check_policy("p", &dynamic, &r).is_ok(), ok, "{reference}");
    }
}

#[test]
fn build_env_rejects() {
    for (name, spec) in [
        ("no equals", "API_KEY"),
        ("reserved", "BAO_TOKEN={{vault://p/x/K}}"),
        ("no placeholder", "API_KEY=plain"),
        ("unresolvable", "API_KEY={{vault://p/x/MISSING}}"),
        ("bad name", "A B={{vault://p/x/K}}"),
    ] {
        assert!(
            block_on(build_env(Vec::new(), &strings(&[spec]), &mut fake)).is_err(),
            "{name}: expected an error"
        );
    }
}

/// A malformed spec may carry a literal secret; the error must not echo it.
#[test]
fn build_env_error_never_echoes_the_spec() {
    let err = block_on(build_env(
        Vec::new(),
        &strings(&["A B=literal-secret"]),
        &mut fake,
    ))
    .unwrap_err()
    .to_string();
    assert!(
        !err.contains("literal-secret") && !err.contains("A B"),
        "error echoed the spec: {err}"
    );
}
