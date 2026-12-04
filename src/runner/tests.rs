use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

use crate::testutil::helper_dir;

/// Serves `vault://` and `bao://` values and records what a run did.
#[derive(Default)]
struct Fake {
    values: HashMap<String, String>,
    dynamic_reads: Arc<Mutex<HashMap<String, usize>>>,
    finished: Arc<AtomicUsize>,
}

impl Session for Fake {
    fn resolve<'a>(&'a mut self, r: &'a Ref) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if r.is_dynamic() {
                *self
                    .dynamic_reads
                    .lock()
                    .unwrap()
                    .entry(r.path.clone())
                    .or_default() += 1;
            }
            self.values
                .get(&r.to_string())
                .cloned()
                .ok_or_else(|| Error::new(Kind::NotFound, "not found"))
        })
    }

    fn finish(&mut self) -> BoxFuture<'_, Vec<String>> {
        self.finished.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { vec!["revoked 1 dynamic credential lease(s) after the run".to_owned()] })
    }
}

/// What the tests can look at after a run.
struct Probe {
    dynamic_reads: Arc<Mutex<HashMap<String, usize>>>,
    finished: Arc<AtomicUsize>,
}

fn runner(mode: &str, values: &[(&str, &str)], extra_env: &[(&str, &str)]) -> (Runner, Probe) {
    let dir = helper_dir();
    let path = std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let values: HashMap<String, String> = values
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let probe = Probe {
        dynamic_reads: Arc::default(),
        finished: Arc::default(),
    };
    let (reads, finished) = (
        Arc::clone(&probe.dynamic_reads),
        Arc::clone(&probe.finished),
    );
    let mut base_env = vec![
        ("KH_TEST_HELPER".to_owned(), mode.to_owned()),
        ("PATH".to_owned(), path.to_string_lossy().into_owned()),
    ];
    // Windows needs it to start any process.
    base_env.extend(std::env::var("SystemRoot").map(|v| ("SystemRoot".to_owned(), v)));
    base_env.extend(
        extra_env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    let r = Runner {
        allow: BTreeSet::from(["kh-helper".to_owned()]),
        scope: "proj".into(),
        dynamic: HashSet::from([
            "aws/creds/deploy".to_owned(),
            "gcp/roleset/viewer/token".to_owned(),
        ]),
        begin: Box::new(move || {
            Box::new(Fake {
                values: values.clone(),
                dynamic_reads: Arc::clone(&reads),
                finished: Arc::clone(&finished),
            })
        }),
        timeout: Duration::ZERO,
        max_output: 0,
        base_env: Some(base_env),
        search_path: Some(path),
        // The test child answers as the askpass helper too.
        helper_program: Some(
            helper_dir().join(format!("kh-helper{}", std::env::consts::EXE_SUFFIX)),
        ),
        preload: None,
        known: Known::default(),
    };
    (r, probe)
}

const STORED: &[(&str, &str)] = &[
    ("vault://proj/dev/TOKEN", "tok-SUPER-secret"),
    ("vault://proj/dev/KEY", "key-123456"),
    ("vault://other/dev/X", "out-of-scope"),
    ("kh://abc23456", "typed-in-the-chat"),
];

fn request(json: serde_json::Value) -> Request {
    serde_json::from_value(json).expect("valid request")
}

#[tokio::test]
async fn injects_and_masks() {
    let (r, _) = runner("echo", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["Bearer {{vault://proj/dev/TOKEN}}", "literal"],
            "env": {"API_KEY": "{{vault://proj/dev/KEY}}"},
        })))
        .await
        .unwrap();
    let all = format!("{}{}", out.stdout, out.stderr);
    assert!(
        !all.contains("SUPER-secret") && !all.contains("key-123456"),
        "value leaked: {all:?}"
    );
    assert!(
        out.stdout
            .contains("Bearer [hidden:vault://proj/dev/TOKEN] literal"),
        "stdout = {:?}",
        out.stdout
    );
    assert!(
        out.stderr.contains("API_KEY=[hidden:vault://proj/dev/KEY]"),
        "stderr = {:?}",
        out.stderr
    );
    assert_eq!(
        out.refs_used,
        ["vault://proj/dev/TOKEN", "vault://proj/dev/KEY"]
    );
}

/// A value the user handed over with /kh is used and masked like any other.
#[tokio::test]
async fn temporary_value_is_injected_and_masked() {
    let (r, _) = runner("echo", STORED, &[]);
    let out = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "args": ["pw={{kh://abc23456}}"]}),
        ))
        .await
        .unwrap();
    assert!(
        !out.stdout.contains("typed-in-the-chat"),
        "value leaked: {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("pw=[hidden:kh://abc23456]"),
        "stdout = {:?}",
        out.stdout
    );
    assert_eq!(out.refs_used, ["kh://abc23456"]);
}

/// `{{file:VAR}}` hands a tool the path of a credential file as an argument
/// or in a variable; the content comes back masked, and an unknown VAR or a
/// placeholder in the command itself is refused.
#[tokio::test]
async fn file_path_in_args() {
    let (r, _) = runner("readfile", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["{{file:CFG}}"],
            "env": {"CONF_PATH": "{{file:CFG}}"},
            "files": {"CFG": "header = Bearer {{vault://proj/dev/TOKEN}}"},
        })))
        .await
        .unwrap();
    assert!(
        !out.stdout.contains("SUPER-secret"),
        "value leaked: {:?}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains("file=header = Bearer [hidden:vault://proj/dev/TOKEN]"),
        "stdout = {:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("same=true"),
        "env did not get the same path: {:?}",
        out.stdout
    );

    let unknown = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "args": ["{{file:NOPE}}"]}),
        ))
        .await
        .unwrap_err();
    assert!(
        unknown.error.to_string().contains("{{file:NOPE}}"),
        "unknown file: {}",
        unknown.error
    );
    let command = r
        .run(&request(serde_json::json!({"command": "{{file:CFG}}"})))
        .await
        .unwrap_err();
    assert!(
        command.error.is(Kind::NotAllowed),
        "command placeholder: {}",
        command.error
    );
    let nested = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "files": {"A": "{{file:A}}"}}),
        ))
        .await;
    assert!(
        nested.is_err(),
        "a file containing {{{{file:...}}}} must be refused"
    );
}

#[tokio::test]
async fn rejects_commands_not_allowed() {
    let (r, probe) = runner("echo", STORED, &[]);
    for cmd in [
        "sh",
        "",
        "../kh-helper",
        "{{vault://proj/dev/TOKEN}}",
        "{{kh://abc23456}}",
    ] {
        let err = r
            .run(&request(serde_json::json!({"command": cmd})))
            .await
            .unwrap_err();
        assert!(
            err.error.is(Kind::NotAllowed),
            "run({cmd:?}) = {}",
            err.error
        );
    }
    assert_eq!(
        probe.finished.load(Ordering::SeqCst),
        0,
        "a refused command opens no session"
    );
}

#[tokio::test]
async fn rejects_out_of_scope() {
    let (r, _) = runner("echo", STORED, &[]);
    let err = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "args": ["{{vault://other/dev/X}}"]}),
        ))
        .await
        .unwrap_err();
    assert!(err.error.is(Kind::OutOfScope), "{}", err.error);
    assert_eq!(
        err.error.to_string(),
        "vault://other/dev/X: reference outside the project scope (proj)"
    );
}

#[tokio::test]
async fn strips_vault_env() {
    let extra = [
        ("BAO_TOKEN", "s.must-not-leak"),
        ("VAULT_TOKEN", "x"),
        ("KEYHOLDER_SCOPE", "proj"),
        ("HOME_OK", "1"),
    ];
    let (r, _) = runner("env", STORED, &extra);
    let out = r
        .run(&request(serde_json::json!({"command": "kh-helper"})))
        .await
        .unwrap();
    for bad in ["BAO_TOKEN", "VAULT_TOKEN", "KEYHOLDER_SCOPE"] {
        assert!(!out.stdout.contains(bad), "{bad} reached the child process");
    }
    assert!(
        out.stdout.contains("HOME_OK"),
        "a regular variable was removed: {:?}",
        out.stdout
    );
    let set = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "env": {"BAO_TOKEN": "x"}}),
        ))
        .await
        .unwrap_err();
    assert_eq!(
        set.error.to_string(),
        "variable name not allowed: \"BAO_TOKEN\""
    );
}

#[tokio::test]
async fn exit_code_and_truncation() {
    let (r, _) = runner("fail", STORED, &[]);
    assert_eq!(
        r.run(&request(serde_json::json!({"command": "kh-helper"})))
            .await
            .unwrap()
            .exit_code,
        3
    );

    let (mut r, _) = runner("big", STORED, &[]);
    r.max_output = 100;
    let out = r
        .run(&request(serde_json::json!({"command": "kh-helper"})))
        .await
        .unwrap();
    assert!(
        out.truncated && out.stdout.len() == 100,
        "truncated={} len={}",
        out.truncated,
        out.stdout.len()
    );
}

/// A command that outlives the limit is killed; what it wrote still comes back.
#[tokio::test]
async fn timeout_kills_the_command() {
    let (mut r, probe) = runner("hang", STORED, &[]);
    r.timeout = Duration::from_millis(1500);
    let start = std::time::Instant::now();
    let out = r
        .run(&request(serde_json::json!({"command": "kh-helper"})))
        .await
        .unwrap();
    assert!(
        out.timed_out && out.exit_code != 0,
        "timed_out={} exit={}",
        out.timed_out,
        out.exit_code
    );
    assert!(out.stdout.contains("started"), "stdout = {:?}", out.stdout);
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "the run waited for the child: {:?}",
        start.elapsed()
    );
    assert_eq!(probe.finished.load(Ordering::SeqCst), 1);
}

const AWS: &[(&str, &str)] = &[
    ("bao://aws/creds/deploy#access_key", "AKIAFAKE0000000001"),
    ("bao://aws/creds/deploy#secret_key", "fake-secret-key-0001"),
];

#[tokio::test]
async fn aws_credentials() {
    // An inherited profile and session token must not mix with the new key.
    let (r, probe) = runner(
        "cloud",
        AWS,
        &[
            ("AWS_PROFILE", "prod"),
            ("AWS_SESSION_TOKEN", "stale-token"),
        ],
    );
    let out = r
        .run(&request(
            serde_json::json!({"command": "kh-helper", "credentials": ["aws:aws/creds/deploy"]}),
        ))
        .await
        .unwrap();
    for want in [
        "AWS_ACCESS_KEY_ID=true:[hidden:bao://aws/creds/deploy#access_key]",
        "AWS_SECRET_ACCESS_KEY=true:[hidden:bao://aws/creds/deploy#secret_key]",
        "AWS_SESSION_TOKEN=false:",
        "AWS_PROFILE=false:",
    ] {
        assert!(
            out.stdout.contains(want),
            "stdout missing {want:?}:\n{}",
            out.stdout
        );
    }
    assert!(
        !out.stdout.contains("AKIAFAKE") && !out.stdout.contains("fake-secret"),
        "value leaked: {}",
        out.stdout
    );
    assert!(probe.dynamic_reads.lock().unwrap()["aws/creds/deploy"] >= 1);
    assert_eq!(probe.finished.load(Ordering::SeqCst), 1);
    assert_eq!(out.notes.len(), 1);
}

#[tokio::test]
async fn gcp_token_file() {
    let (r, _) = runner(
        "cloud",
        &[(
            "bao://gcp/roleset/viewer/token#token",
            "ya29.fake-access-token",
        )],
        &[],
    );
    let out = r.run(&request(serde_json::json!({"command": "kh-helper", "credentials": ["gcp:gcp/roleset/viewer/token"]}))).await.unwrap();
    assert!(
        out.stdout
            .contains("TOKEN_FILE=[hidden:bao://gcp/roleset/viewer/token#token]"),
        "token file not passed:\n{}",
        out.stdout
    );
    let path = out.stderr.trim();
    assert!(!path.is_empty(), "no token file path");
    assert!(
        !Path::new(path).exists(),
        "token file {path} still exists after the run"
    );
}

#[tokio::test]
async fn dynamic_path_not_allowed() {
    let (r, probe) = runner("cloud", &[], &[]);
    let err = r.run(&request(serde_json::json!({"command": "kh-helper", "args": ["{{bao://aws/creds/admin#access_key}}"]}))).await.unwrap_err();
    assert!(err.error.is(Kind::DynamicNotAllowed), "{}", err.error);
    assert!(
        !probe
            .dynamic_reads
            .lock()
            .unwrap()
            .contains_key("aws/creds/admin"),
        "a path outside KEYHOLDER_DYNAMIC was read"
    );
    assert_eq!(
        probe.finished.load(Ordering::SeqCst),
        1,
        "a refused run still releases what it created"
    );
}

#[test]
fn credentials_conflicts() {
    for req in [
        serde_json::json!({"command": "x", "credentials": ["azure:x/y"]}),
        serde_json::json!({"command": "x", "credentials": ["aws:"]}),
        serde_json::json!({"command": "x", "credentials": ["aws:a/../b"]}),
        serde_json::json!({"command": "x", "credentials": ["aws:aws/creds/a"], "env": {"AWS_ACCESS_KEY_ID": "x"}}),
        serde_json::json!({"command": "x", "env": {"A": "1"}, "files": {"A": "2"}}),
    ] {
        assert!(
            expand_credentials(&request(req.clone())).is_err(),
            "expand_credentials({req}) accepted"
        );
    }
}

#[test]
fn unknown_request_fields_are_refused() {
    assert!(
        serde_json::from_value::<Request>(serde_json::json!({"command": "curl", "shell": true}))
            .is_err()
    );
    assert!(serde_json::from_value::<Request>(serde_json::json!({"args": []})).is_err());
}

#[tokio::test]
async fn stdin_reaches_the_command_and_comes_back_masked() {
    let (r, _) = runner("stdin", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "stdin": "user\n{{vault://proj/dev/TOKEN}}\n",
        })))
        .await
        .unwrap();
    assert_eq!(out.stdout, "stdin=user\n[hidden:vault://proj/dev/TOKEN]\n");
    assert_eq!(out.refs_used, ["vault://proj/dev/TOKEN"]);
}

#[tokio::test]
async fn a_command_that_ignores_its_stdin_still_runs() {
    let (r, _) = runner("echo", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["hello"],
            "stdin": "{{vault://proj/dev/TOKEN}}".repeat(10_000),
        })))
        .await
        .unwrap();
    assert_eq!(out.stdout, "hello\n");
}

#[tokio::test]
async fn askpass_answers_each_question_and_the_answer_is_masked() {
    let (r, _) = runner("ask", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["Username for 'https://git.example.test': ", "Password for 'https://git.example.test': ", "PIN: "],
            "askpass": [
                { "prompt": "username", "answer": "ci-bot" },
                { "prompt": "Password", "answer": "{{vault://proj/dev/TOKEN}}" },
            ],
        })))
        .await
        .unwrap();
    assert_eq!(
        out.stdout,
        "answer=ci-bot ok=true\nanswer=[hidden:vault://proj/dev/TOKEN] ok=true\nanswer= ok=false\n"
    );
    assert!(
        !out.stderr.contains("tok-SUPER-secret"),
        "the helper's complaint about the unanswered question has no value: {}",
        out.stderr
    );
}

#[tokio::test]
async fn one_askpass_answer_serves_every_question() {
    let (r, _) = runner("ask", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["[sudo] password for ana: ", "ana@host's password: "],
            "askpass": "{{kh://abc23456}}",
        })))
        .await
        .unwrap();
    assert_eq!(
        out.stdout,
        "answer=[hidden:kh://abc23456] ok=true\nanswer=[hidden:kh://abc23456] ok=true\n"
    );
}

#[tokio::test]
async fn a_reference_in_an_askpass_prompt_is_refused() {
    let (r, probe) = runner("ask", STORED, &[]);
    let failure = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "askpass": [{ "prompt": "{{vault://proj/dev/TOKEN}}", "answer": "x" }],
        })))
        .await
        .unwrap_err();
    assert!(failure.error.to_string().contains("not in \"prompt\""));
    assert_eq!(probe.finished.load(Ordering::SeqCst), 1);
}

/// The limit cuts the output after masking: a value that straddles the cut
/// must not leave its beginning behind.
#[tokio::test]
async fn a_value_at_the_cut_is_not_shown_in_part() {
    for filler in [80usize, 90, 95, 99, 100, 105] {
        let (mut r, _) = runner("tail", STORED, &[]);
        r.max_output = 100;
        let out = r
            .run(&request(serde_json::json!({
                "command": "kh-helper",
                "args": [filler.to_string(), "{{vault://proj/dev/TOKEN}}"],
            })))
            .await
            .unwrap();
        assert!(out.stdout.len() <= 100, "{filler}: {}", out.stdout.len());
        let rest = out.stdout.trim_start_matches('x');
        assert!(
            rest.is_empty() || "[hidden:vault://proj/dev/TOKEN]".starts_with(rest),
            "{filler}: after the filler comes the label or part of it, never the value: {rest:?}"
        );
        assert_eq!(
            out.truncated,
            filler + "[hidden:vault://proj/dev/TOKEN]".len() > 100,
            "{filler}"
        );
    }
}

/// A timeout ends what the command started, not only the command.
#[cfg(unix)]
#[tokio::test]
async fn a_timeout_ends_the_commands_own_children() {
    let (mut r, _) = runner("family", STORED, &[]);
    r.timeout = Duration::from_millis(500);
    let out = r
        .run(&request(serde_json::json!({ "command": "kh-helper" })))
        .await
        .unwrap();
    assert!(out.timed_out);
    let pid: i32 = out
        .stdout
        .trim()
        .strip_prefix("child=")
        .and_then(|pid| pid.parse().ok())
        .expect("the helper says its child's id");
    assert!(pid > 0);
    // Signal 0 only asks whether the process is there.
    let gone = (0..100).any(|_| {
        // SAFETY: kill with signal 0 sends nothing.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        if alive {
            std::thread::sleep(Duration::from_millis(20));
        }
        !alive
    });
    assert!(gone, "the child of the timed-out command is still running");
}

/// A private key from the vault reaches the real ssh tools through an agent
/// of the run, with its passphrase answered by the run's askpass.
#[cfg(unix)]
#[tokio::test]
async fn ssh_keys_live_in_an_agent_for_the_run() {
    let tools = ["ssh-keygen", "ssh-agent", "ssh-add"];
    let system_path = std::env::var_os("PATH").unwrap_or_default();
    if tools
        .iter()
        .any(|tool| look_path(tool, &system_path).is_none())
    {
        eprintln!("skipped: needs ssh-keygen, ssh-agent and ssh-add");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let keygen = |name: &str, passphrase: &str| {
        let path = dir.path().join(name);
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-C", name, "-N", passphrase, "-f"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        std::fs::read_to_string(path).unwrap()
    };
    let plain = keygen("kh-plain-key", "");
    let locked = keygen("kh-locked-key", "pp-fake-passphrase");
    let values = [
        ("vault://proj/ssh/PLAIN", plain.as_str()),
        ("vault://proj/ssh/LOCKED", locked.as_str()),
        ("vault://proj/ssh/PASSPHRASE", "pp-fake-passphrase"),
    ];
    let (mut r, _) = runner("echo", &values, &[]);
    r.allow.insert("ssh-add".to_owned());

    let out = r
        .run(&request(serde_json::json!({
            "command": "ssh-add",
            "args": ["-l"],
            "ssh_keys": ["{{vault://proj/ssh/PLAIN}}", "{{vault://proj/ssh/LOCKED}}"],
            "askpass": "{{vault://proj/ssh/PASSPHRASE}}",
        })))
        .await
        .unwrap();
    assert_eq!(out.exit_code, 0, "{} {}", out.stdout, out.stderr);
    assert!(out.stdout.contains("kh-plain-key"), "{}", out.stdout);
    assert!(out.stdout.contains("kh-locked-key"), "{}", out.stdout);

    // Without the passphrase the locked key is refused, by name of the
    // entry and never with a value.
    let failure = r
        .run(&request(serde_json::json!({
            "command": "ssh-add",
            "args": ["-l"],
            "ssh_keys": ["{{vault://proj/ssh/LOCKED}}"],
        })))
        .await
        .unwrap_err();
    let message = failure.error.to_string();
    assert!(
        message.starts_with("ssh_keys[0]: ssh-add refused the key"),
        "{message}"
    );

    // Outside a run that asks for it there is no agent.
    let out = r
        .run(&request(
            serde_json::json!({ "command": "ssh-add", "args": ["-l"] }),
        ))
        .await
        .unwrap();
    assert_ne!(out.exit_code, 0);
}

/// A program that reads a password only from its terminal gets one, and the
/// answer is typed when it asks.
#[cfg(unix)]
#[tokio::test]
async fn a_terminal_prompt_is_answered_and_the_answer_is_not_shown() {
    let (r, _) = runner("getpass", STORED, &[]);
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "prompts": [{ "prompt": "password", "answer": "{{vault://proj/dev/TOKEN}}" }],
        })))
        .await
        .unwrap();
    assert_eq!(out.exit_code, 0, "{}", out.stdout);
    assert_eq!(
        out.stdout,
        "Password: \ngot=[hidden:vault://proj/dev/TOKEN]\n"
    );
    assert_eq!(out.stderr, "");
    assert_eq!(out.refs_used, ["vault://proj/dev/TOKEN"]);
}

/// A program that asks the same thing again was not satisfied: the run ends
/// there instead of typing the value over and over.
#[cfg(unix)]
#[tokio::test]
async fn a_question_asked_again_ends_the_run() {
    let (r, _) = runner("getpass", STORED, &[]);
    let failure = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["2"],
            "prompts": [{ "prompt": "password", "answer": "{{vault://proj/dev/TOKEN}}" }],
        })))
        .await
        .unwrap_err();
    assert_eq!(
        failure.error.to_string(),
        "run \"kh-helper\": the program asked again: the answer was not accepted"
    );
}

/// A value from the vault is never typed into a terminal that would print
/// it back.
#[cfg(unix)]
#[tokio::test]
async fn nothing_is_typed_while_the_terminal_echoes() {
    let (r, _) = runner("echoing", STORED, &[]);
    let failure = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "prompts": [{ "prompt": "password", "answer": "{{vault://proj/dev/TOKEN}}" }],
        })))
        .await
        .unwrap_err();
    let message = failure.error.to_string();
    assert!(
        message.contains("still echoing; nothing was typed"),
        "{message}"
    );
}

#[tokio::test]
async fn prompts_and_stdin_do_not_go_together() {
    let (r, _) = runner("echo", STORED, &[]);
    let failure = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "stdin": "x",
            "prompts": [{ "prompt": "password", "answer": "y" }],
        })))
        .await
        .unwrap_err();
    assert!(
        failure
            .error
            .to_string()
            .contains("stdin cannot be given too")
    );
    let failure = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "prompts": [{ "prompt": " ", "answer": "y" }],
        })))
        .await
        .unwrap_err();
    assert!(failure.error.to_string().contains("each entry needs"));
}

/// A value a run resolved stays hidden in later runs that do not name it:
/// a command may have saved it, as gh auth login and aws configure set do.
#[tokio::test]
async fn a_value_from_an_earlier_run_stays_hidden() {
    let (r, _) = runner("echo", STORED, &[]);
    r.run(&request(serde_json::json!({
        "command": "kh-helper",
        "args": ["{{vault://proj/dev/TOKEN}}"],
    })))
    .await
    .unwrap();
    // The value comes back as a plain argument now, as if read from a file
    // the first run wrote.
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["tok-SUPER-secret"],
        })))
        .await
        .unwrap();
    assert!(out.refs_used.is_empty());
    assert!(
        out.stdout.contains("[hidden:vault://proj/dev/TOKEN]") && !out.stdout.contains("tok-SUPER"),
        "{}",
        out.stdout
    );
}

/// The preloaded values are hidden from the first run on.
#[tokio::test]
async fn preloaded_values_are_hidden_without_a_reference() {
    let (mut r, _) = runner("echo", STORED, &[]);
    r.preload = Some(Box::new(|| {
        Box::pin(async { vec![("key-123456".to_owned(), "vault://proj/dev/KEY".to_owned())] })
    }));
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "args": ["key-123456"],
        })))
        .await
        .unwrap();
    assert!(
        out.stdout.contains("[hidden:vault://proj/dev/KEY]"),
        "{}",
        out.stdout
    );
}

/// A credential variable in the server's environment does not reach the
/// command; set by the request, from a reference, it does.
#[tokio::test]
async fn inherited_credential_variables_are_dropped() {
    let (r, _) = runner(
        "env",
        STORED,
        &[
            ("GH_TOKEN", "gh-inherited"),
            ("AWS_SECRET_ACCESS_KEY", "aws-inherited"),
            ("AWS_REGION", "us-east-1"),
        ],
    );
    let out = r
        .run(&request(serde_json::json!({
            "command": "kh-helper",
            "env": { "GH_TOKEN": "{{vault://proj/dev/TOKEN}}" },
        })))
        .await
        .unwrap();
    // The child prints the names of its variables.
    let names: Vec<&str> = out.stdout.lines().collect();
    assert!(names.contains(&"GH_TOKEN"), "{names:?}");
    assert!(!names.contains(&"AWS_SECRET_ACCESS_KEY"), "{names:?}");
    assert!(names.contains(&"AWS_REGION"), "{names:?}");
}
