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
