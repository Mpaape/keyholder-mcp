//! kh-tutorials runs the executable tutorials.
//!
//! Each case drives the real binaries against a real OpenBao started for the
//! run, with fake secrets, and writes what a reader would see to
//! `demo/tutorials/<name>/out/`. `check` compares that with the recorded
//! `expected/`, which the documentation pages include; so the pages cannot
//! drift from what the code does.
//!
//! ```text
//! kh-tutorials list
//! kh-tutorials run   <name>|all [case]   run and write out/
//! kh-tutorials check <name>|all          compare out/ with expected/
//! kh-tutorials test  <name>|all          run, then check
//! kh-tutorials accept <name>|all         record out/ as the new expected/
//! ```
//!
//! `KH_BIN_DIR=<dir>` uses prebuilt `keyholder-mcp` and `khcall` instead of
//! building them. `bao` and each tutorial's own programs must be on `PATH`.

mod echo;
mod harness;
mod normalize;
mod tutorials {
    pub mod access;
    pub mod clis;
    pub mod cloud;
    pub mod console;
    pub mod database;
    pub mod engines;
    pub mod guardrails;
    pub mod handover;
    pub mod hashicorp_vault;
    pub mod logins;
    pub mod masking;
    pub mod personal;
    pub mod providers;
    pub mod quickstart;
    pub mod server;
    pub mod vault_logins;
}

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use harness::{Ctx, ENV_IN_CONTAINER, Result, Tutorial};

const TUTORIALS: &[&Tutorial] = &[
    &tutorials::quickstart::TUTORIAL,
    &tutorials::personal::TUTORIAL,
    &tutorials::access::TUTORIAL,
    &tutorials::guardrails::TUTORIAL,
    &tutorials::masking::TUTORIAL,
    &tutorials::handover::TUTORIAL,
    &tutorials::logins::TUTORIAL,
    &tutorials::providers::TUTORIAL,
    &tutorials::vault_logins::TUTORIAL,
    &tutorials::engines::TUTORIAL,
    &tutorials::hashicorp_vault::TUTORIAL,
    &tutorials::console::TUTORIAL,
    &tutorials::clis::TUTORIAL,
    &tutorials::database::TUTORIAL,
    &tutorials::cloud::TUTORIAL,
    &tutorials::server::TUTORIAL,
];

const USAGE: &str = "usage: kh-tutorials list
       kh-tutorials run   <name>|all [case]
       kh-tutorials check <name>|all
       kh-tutorials test  <name>|all
       kh-tutorials accept <name>|all";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome = match args.as_slice() {
        ["list"] => {
            for t in TUTORIALS {
                println!("{:<11} {}", t.name, t.about);
            }
            Ok(true)
        }
        ["run", name] => each(name, |t, root| run(t, root, None).map(|()| true)),
        ["run", name, case] => each(name, |t, root| run(t, root, Some(case)).map(|()| true)),
        ["check", name] => each(name, check),
        ["test", name] => each(name, |t, root| {
            run(t, root, None)?;
            check(t, root)
        }),
        ["accept", name] => each(name, |t, root| accept(t, root).map(|()| true)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("kh-tutorials: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Applies `action` to one tutorial or to all of them. `Ok(false)` when any
/// of them reported a difference.
fn each(name: &str, action: impl Fn(&Tutorial, &Path) -> Result<bool>) -> Result<bool> {
    let root = repository_root()?;
    let chosen: Vec<&Tutorial> = TUTORIALS
        .iter()
        .copied()
        .filter(|t| name == "all" || t.name == name)
        .collect();
    if chosen.is_empty() {
        return Err(format!("no tutorial named {name:?}; try `kh-tutorials list`").into());
    }
    let mut all_good = true;
    for tutorial in chosen {
        println!("== {}", tutorial.name);
        all_good &= action(tutorial, &root)?;
    }
    Ok(all_good)
}

/// The directory that holds `demo/tutorials`, found from the current one.
fn repository_root() -> Result<PathBuf> {
    let start = std::env::current_dir()?;
    start
        .ancestors()
        .find(|dir| dir.join("demo/tutorials").is_dir() && dir.join("Cargo.toml").is_file())
        .map(Path::to_owned)
        .ok_or_else(|| "run kh-tutorials inside the keyholder-mcp repository".into())
}

/// Where `keyholder-mcp` and `khcall` are: `KH_BIN_DIR`, or a fresh debug
/// build of the workspace.
fn binaries(root: &Path) -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("KH_BIN_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let built = Command::new("cargo")
        .args([
            "build",
            "--quiet",
            "--locked",
            "--bins",
            "-p",
            "keyholder-mcp",
        ])
        .current_dir(root)
        .status()
        .map_err(|e| format!("cargo build: {e}"))?;
    if !built.success() {
        return Err("cargo build failed".into());
    }
    Ok(root.join("target/debug"))
}

/// Fails early, with the name, when a program the tutorial runs is missing.
fn require(programs: &[&str], bin_dir: &Path) -> Result<()> {
    let mut dirs = vec![bin_dir.to_owned()];
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let extension = std::env::consts::EXE_SUFFIX;
    let missing: Vec<&str> = programs
        .iter()
        .copied()
        .filter(|program| {
            !dirs
                .iter()
                .any(|dir| dir.join(format!("{program}{extension}")).is_file())
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("not found on PATH: {}", missing.join(", ")).into())
    }
}

/// Runs every case of a tutorial, or one of them, and writes `out/`.
fn run(tutorial: &Tutorial, root: &Path, only: Option<&str>) -> Result<()> {
    let cases: Vec<_> = tutorial
        .cases
        .iter()
        .filter(|case| only.is_none_or(|id| id == case.id))
        .collect();
    if cases.is_empty() {
        let known: Vec<&str> = tutorial.cases.iter().map(|case| case.id).collect();
        return Err(format!(
            "{} has no such case; it has {}",
            tutorial.name,
            known.join(", ")
        )
        .into());
    }
    let bin_dir = binaries(root)?;
    let inside = std::env::var_os(ENV_IN_CONTAINER).is_some();
    if let (Some(dockerfile), false) = (tutorial.image, inside) {
        require(&["docker", "bao", "keyholder-mcp", "khcall"], &bin_dir)?;
        return in_container(tutorial, root, only, dockerfile, &bin_dir, cases.len());
    }
    let mut needed = vec!["bao", "keyholder-mcp", "khcall"];
    needed.extend(tutorial.needs);
    require(&needed, &bin_dir)?;

    let out = harness::out_dir(root, tutorial);
    // Inside a container the directory is a mount, given empty.
    if only.is_none() && out.is_dir() && !inside {
        std::fs::remove_dir_all(&out)?;
    }
    let mut ctx = Ctx::new(root, tutorial, &bin_dir)?;
    if let Some(prepare) = tutorial.prepare {
        prepare(&mut ctx)?;
    }
    if tutorial.dev_vault {
        ctx.start_dev_vault()?;
    }
    (tutorial.setup)(&mut ctx)?;
    for case in &cases {
        ctx.begin_case(case.id);
        (case.run)(&mut ctx).map_err(|e| format!("{} {}: {e}", tutorial.name, case.id))?;
    }
    println!("RESULT: out/ written ({} cases)", cases.len());
    Ok(())
}

/// A container that is removed when the run ends, however it ends.
struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "--force", &self.0])
            .output();
    }
}

/// The full path of a program on `PATH`.
fn find(program: &str) -> Result<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("not found on PATH: {program}").into())
}

/// Runs `docker` and fails with what it printed when it fails.
fn docker(args: &[&str], stdin: Option<&str>) -> Result<String> {
    use std::io::Write as _;
    let mut child = Command::new("docker")
        .args(args)
        .stdin(if stdin.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("docker: {e}"))?;
    if let (Some(text), Some(mut input)) = (stdin, child.stdin.take()) {
        input.write_all(text.as_bytes())?;
    }
    let done = child.wait_with_output()?;
    if !done.status.success() {
        return Err(format!(
            "docker {}: {}",
            args.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&done.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned())
}

/// Runs a tutorial inside a container of its own image: builds the image
/// from the tutorial's Dockerfile, starts it, runs this same program in it
/// as the unprivileged `agent` user, and brings the case files back.
fn in_container(
    tutorial: &Tutorial,
    root: &Path,
    only: Option<&str>,
    dockerfile: &str,
    bin_dir: &Path,
    cases: usize,
) -> Result<()> {
    let image = format!("kh-tutorial-{}", tutorial.name);
    // The Dockerfile comes from standard input: nothing else is sent.
    docker(
        &["build", "--quiet", "--tag", &image, "-"],
        Some(dockerfile),
    )?;

    let out = tempfile::Builder::new()
        .prefix("kh-tutorial-out-")
        .tempdir()?;
    #[cfg(unix)]
    {
        // The container's user is another one: it must be able to write here.
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(out.path(), std::fs::Permissions::from_mode(0o777))?;
    }
    let name = format!("{image}-{}", std::process::id());
    let mount = |from: &Path, to: &str, mode: &str| format!("{}:{to}{mode}", from.display());
    let this = std::env::current_exe()?;
    docker(
        &[
            "run",
            "--detach",
            "--rm",
            "--name",
            &name,
            "--volume",
            &mount(root, "/repo", ":ro"),
            "--volume",
            &mount(bin_dir, "/kh/bin", ":ro"),
            "--volume",
            &mount(&find("bao")?, "/kh/bao/bao", ":ro"),
            "--volume",
            &mount(&this, "/kh/kh-tutorials", ":ro"),
            "--volume",
            &mount(out.path(), "/out", ""),
            &image,
        ],
        None,
    )?;
    let container = Container(name);

    let mut inner = vec![
        "exec",
        "--user",
        "agent",
        "--workdir",
        "/repo",
        "--env",
        "KH_IN_CONTAINER=1",
        "--env",
        "KH_BIN_DIR=/kh/bin",
        "--env",
        "KH_OUT_DIR=/out",
        "--env",
        "HOME=/home/agent",
        "--env",
        "PATH=/kh/bao:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        &container.0,
        "/kh/kh-tutorials",
        "run",
        tutorial.name,
    ];
    inner.extend(only);
    let ran = Command::new("docker")
        .args(&inner)
        .stdout(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("docker exec: {e}"))?;
    if !ran.success() {
        return Err(format!("{} failed inside its container", tutorial.name).into());
    }

    let target = root.join("demo/tutorials").join(tutorial.name).join("out");
    if only.is_none() && target.is_dir() {
        std::fs::remove_dir_all(&target)?;
    }
    std::fs::create_dir_all(&target)?;
    for entry in std::fs::read_dir(out.path())?.flatten() {
        std::fs::copy(entry.path(), target.join(entry.file_name()))?;
    }
    println!("RESULT: out/ written ({cases} cases, in a container)");
    Ok(())
}

/// Compares `out/` with `expected/`, file by file, and prints what differs.
fn check(tutorial: &Tutorial, root: &Path) -> Result<bool> {
    let dir = root.join("demo/tutorials").join(tutorial.name);
    let (expected, out) = (dir.join("expected"), dir.join("out"));
    let mut names: Vec<String> = [&expected, &out]
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.dedup();
    let mut same = !names.is_empty();
    for name in names {
        let want = std::fs::read_to_string(expected.join(&name)).ok();
        let got = std::fs::read_to_string(out.join(&name)).ok();
        match (want, got) {
            (Some(want), Some(got)) if want == got => {}
            (Some(want), Some(got)) => {
                same = false;
                println!("--- expected/{name}\n+++ out/{name}");
                print!("{}", difference(&want, &got));
            }
            (Some(_), None) => {
                same = false;
                println!("only in expected/: {name}");
            }
            (None, _) => {
                same = false;
                println!("only in out/: {name}");
            }
        }
    }
    println!(
        "RESULT: out/ {} expected/",
        if same { "matches" } else { "differs from" }
    );
    Ok(same)
}

/// Records the last run as what the tutorial is expected to print: `out/`
/// becomes `expected/`, file for file. For an output that changed on purpose,
/// after reading it.
fn accept(tutorial: &Tutorial, root: &Path) -> Result<()> {
    let dir = root.join("demo/tutorials").join(tutorial.name);
    let (expected, out) = (dir.join("expected"), dir.join("out"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(&out)
        .map_err(|e| format!("{}: {e}; run the tutorial first", out.display()))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("{} is empty; run the tutorial first", out.display()).into());
    }
    if expected.is_dir() {
        std::fs::remove_dir_all(&expected)?;
    }
    std::fs::create_dir_all(&expected)?;
    for file in &files {
        if let Some(name) = file.file_name() {
            std::fs::copy(file, expected.join(name))?;
        }
    }
    println!("RESULT: expected/ recorded ({} cases)", files.len());
    Ok(())
}

/// The lines that differ, `-` for the expected one and `+` for the one the
/// run produced, with the lines around them.
fn difference(want: &str, got: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    // Longest common subsequence, by the lengths of the common tails.
    let mut tail = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            tail[i][j] = if a[i] == b[j] {
                tail[i + 1][j + 1] + 1
            } else {
                tail[i + 1][j].max(tail[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut text) = (0, 0, String::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            text.push_str(&format!(" {}\n", a[i]));
            (i, j) = (i + 1, j + 1);
        } else if i < a.len() && (j == b.len() || tail[i + 1][j] >= tail[i][j + 1]) {
            text.push_str(&format!("-{}\n", a[i]));
            i += 1;
        } else {
            text.push_str(&format!("+{}\n", b[j]));
            j += 1;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difference_marks_only_what_changed() {
        assert_eq!(
            difference("a\nb\nc\n", "a\nB\nc\nd\n"),
            " a\n-b\n+B\n c\n+d\n"
        );
        assert_eq!(difference("same\n", "same\n"), " same\n");
    }

    #[test]
    fn tutorials_have_distinct_names_and_cases() {
        let mut names: Vec<&str> = TUTORIALS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TUTORIALS.len());
        for t in TUTORIALS {
            let mut ids: Vec<&str> = t.cases.iter().map(|case| case.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), t.cases.len(), "{}", t.name);
        }
    }
}
