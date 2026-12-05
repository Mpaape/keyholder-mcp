use std::collections::BTreeMap;
use std::sync::Mutex;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

/// What the fake OpenBao holds and how it answers.
#[derive(Default)]
pub(crate) struct Vault {
    pub(crate) unwrap_status: u16,
    /// The wrapped value is an AppRole secret id, not a token.
    pub(crate) wraps_secret_id: bool,
    pub(crate) sealed: bool,
    pub(crate) deny_cubbyhole: bool,
    pub(crate) cubbyhole: BTreeMap<String, Value>,
    pub(crate) revoked: Vec<String>,
    /// Every request line received, to check what was and was not asked.
    pub(crate) seen: Vec<String>,
}

pub(crate) type Shared = Arc<Mutex<Vault>>;

fn answer(vault: &Shared, method: &str, target: &str, body: &[u8]) -> (u16, Value) {
    let mut v = vault.lock().unwrap();
    v.seen.push(format!("{method} {target}"));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = path.trim_start_matches("/v1/");
    if let Some(id) = path.strip_prefix("cubbyhole/keyholder") {
        if v.deny_cubbyhole {
            return (403, json!({"errors": ["permission denied"]}));
        }
        let id = id.trim_start_matches('/').to_owned();
        return match method {
            "GET" if query.contains("list=true") => {
                match v.cubbyhole.keys().cloned().collect::<Vec<_>>() {
                    keys if keys.is_empty() => (404, json!({"errors": []})),
                    keys => (200, json!({"data": {"keys": keys}})),
                }
            }
            "GET" => v
                .cubbyhole
                .get(&id)
                .map_or((404, json!({"errors": []})), |d| (200, json!({"data": d}))),
            "POST" | "PUT" => {
                v.cubbyhole
                    .insert(id, serde_json::from_slice(body).unwrap());
                (204, Value::Null)
            }
            "DELETE" => {
                v.cubbyhole.remove(&id);
                (204, Value::Null)
            }
            _ => (405, Value::Null),
        };
    }
    let sent: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let logged_in = |ok: bool| {
        if ok {
            (
                200,
                json!({"auth": {"client_token": "s.logged-in", "lease_duration": 1800}}),
            )
        } else {
            (400, json!({"errors": ["invalid credentials"]}))
        }
    };
    match (method, path) {
        ("PUT", "sys/wrapping/unwrap") if v.unwrap_status == 200 && v.wraps_secret_id => (
            200,
            json!({"data": {"secret_id": "sid-fake", "secret_id_accessor": "x"}}),
        ),
        ("POST", "auth/approle/login") => {
            logged_in(sent["role_id"] == "role-fake" && sent["secret_id"] == "sid-fake")
        }
        ("POST", "auth/userpass/login/ana") | ("POST", "auth/ldap/login/ana") => {
            logged_in(sent["password"] == "pw-fake")
        }
        ("POST", "auth/jwt/login") | ("POST", "auth/kubernetes/login") => {
            logged_in(sent["role"] == "agent" && sent["jwt"] == "jwt-fake")
        }
        ("POST", "auth/cert/login") => logged_in(sent["name"] == "agent" || sent["name"].is_null()),
        ("PUT", "sys/wrapping/unwrap") if v.unwrap_status == 200 => (
            200,
            json!({"auth": {"client_token": "s.session", "lease_duration": 3600}}),
        ),
        ("PUT", "sys/wrapping/unwrap") => (v.unwrap_status, json!({"errors": ["refused"]})),
        ("GET", "sys/seal-status") => (
            200,
            json!({"type": "shamir", "initialized": true, "sealed": v.sealed, "t": 2, "n": 3}),
        ),
        // The client asks for sealedcode=299 and friends, so a sealed vault
        // answers with a success code here.
        ("GET", "sys/health") => (
            200,
            json!({"initialized": true, "sealed": v.sealed, "standby": false, "version": "2.7.1"}),
        ),
        ("GET", "secret/metadata/my-project/") => {
            (200, json!({"data": {"keys": ["dev", "nested/"]}}))
        }
        ("GET", "secret/metadata/my-project/nested/") => (200, json!({"data": {"keys": ["deep"]}})),
        ("GET", "secret/data/my-project/dev") => (
            200,
            json!({"data": {"data": {"API_TOKEN": "tok-fake", "PORT": 8080}, "metadata": {"version": 3}}}),
        ),
        ("GET", "secret/data/my-project/nested/deep") => (
            200,
            json!({"data": {"data": {"K": "v"}, "metadata": {"version": 1}}}),
        ),
        ("GET", "secret/data/my-project/forbidden") => {
            (403, json!({"errors": ["permission denied"]}))
        }
        // A project with nothing stored: no listing, and the policy covers
        // only what is under the path, not the path itself.
        ("GET", "secret/data/new-project") | ("GET", "secret/metadata/locked/") => {
            (403, json!({"errors": ["permission denied"]}))
        }
        ("GET", "aws/creds/deploy") => (
            200,
            json!({"lease_id": "aws/creds/deploy/abc", "data": {"access_key": "AKIAFAKE", "secret_key": "fake-secret", "session_token": null, "ttl": 900}}),
        ),
        // An engine that makes the secret from what is asked.
        ("POST", "pki/issue/agent") => (
            200,
            json!({"lease_id": "pki/issue/agent/xyz", "data": {
                "certificate": format!("CERT for {}", sent["common_name"].as_str().unwrap_or("?")),
                "private_key": "KEY-fake",
                "serial_number": "01:02"
            }}),
        ),
        ("PUT", "sys/leases/revoke") => {
            let id = serde_json::from_slice::<Value>(body).unwrap()["lease_id"]
                .as_str()
                .unwrap()
                .to_owned();
            v.revoked.push(id);
            (204, Value::Null)
        }
        ("GET", "auth/token/lookup-self") => (
            200,
            json!({"data": {"ttl": 3555, "expire_time": "2026-10-16T01:37:34Z", "renewable": true, "policies": ["default", "my-project-read"]}}),
        ),
        _ => (404, json!({"errors": []})),
    }
}

/// One HTTP/1.1 request per connection: enough for a client that is told to
/// close after each answer.
async fn serve_one(mut stream: TcpStream, vault: Shared) {
    let mut buf = Vec::new();
    let head_end = loop {
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let length = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while buf.len() < head_end + length {
        let mut chunk = [0u8; 4096];
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let mut request_line = head.lines().next().unwrap_or_default().split(' ');
    let (method, target) = (
        request_line.next().unwrap_or_default(),
        request_line.next().unwrap_or_default(),
    );
    let (status, body) = answer(&vault, method, target, &buf[head_end..]);
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let response = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

/// Starts the fake vault and returns how to reach it.
pub(crate) async fn start(vault: Vault) -> (Config, Shared) {
    let shared = Arc::new(Mutex::new(vault));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::clone(&shared);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve_one(stream, Arc::clone(&state)));
        }
    });
    (
        Config {
            addr,
            token: Some("s.session".into()),
            ..Config::default()
        },
        shared,
    )
}

fn wrapped(cfg: Config) -> Config {
    Config {
        token: None,
        wrapping_token: Some("wrapped".into()),
        ..cfg
    }
}

async fn open_err(cfg: &Config) -> Error {
    Store::open(cfg, "secret", "my-project")
        .await
        .err()
        .expect("open must fail")
}

#[test]
fn clean_err_hides_the_url_and_body() {
    let denied = clean_err("read p", CallError::Status(403));
    assert!(denied.is(Kind::Denied));
    assert!(
        !denied.to_string().contains("http"),
        "message leaked the URL: {denied}"
    );
    assert_eq!(
        clean_err("read p", CallError::Status(500)).to_string(),
        "read p: vault returned HTTP 500"
    );
}

#[tokio::test]
async fn open_unwraps_once() {
    let (cfg, vault) = start(Vault {
        unwrap_status: 200,
        ..Vault::default()
    })
    .await;
    let store = Store::open(&wrapped(cfg), "/secret/", "my-project/")
        .await
        .unwrap();
    assert_eq!(
        (store.mount.as_str(), store.scope.as_str()),
        ("secret", "my-project")
    );
    assert!(store.expires_at.is_some());
    assert_eq!(vault.lock().unwrap().seen, ["PUT /v1/sys/wrapping/unwrap"]);
}

/// What the fake vault accepts as the password of the user `ana`.
const LOGIN_VALUE: &str = "pw-fake";

/// Every login method ends with a session of its own token, and asks the
/// vault exactly once.
#[tokio::test]
async fn open_logs_in_with_each_method() {
    let cases: Vec<(Login, Option<&str>, &str)> = vec![
        (
            Login::AppRole {
                role_id: "role-fake".into(),
                secret_id: Some("sid-fake".into()),
            },
            None,
            "POST /v1/auth/approle/login",
        ),
        (
            Login::Password {
                username: "ana".into(),
                password: LOGIN_VALUE.into(),
            },
            None,
            "POST /v1/auth/userpass/login/ana",
        ),
        (
            Login::Password {
                username: "ana".into(),
                password: LOGIN_VALUE.into(),
            },
            Some("ldap"),
            "POST /v1/auth/ldap/login/ana",
        ),
        (
            Login::Jwt {
                role: "agent".into(),
                jwt: "jwt-fake".into(),
            },
            None,
            "POST /v1/auth/jwt/login",
        ),
        (
            Login::Jwt {
                role: "agent".into(),
                jwt: "jwt-fake".into(),
            },
            Some("kubernetes"),
            "POST /v1/auth/kubernetes/login",
        ),
        (
            Login::Cert {
                name: Some("agent".into()),
            },
            None,
            "POST /v1/auth/cert/login",
        ),
    ];
    for (login, mount, want) in cases {
        let (cfg, vault) = start(Vault::default()).await;
        let cfg = Config {
            token: None,
            login: Some(login),
            auth_mount: mount.map(str::to_owned),
            ..cfg
        };
        let store = Store::open(&cfg, "secret", "my-project").await.unwrap();
        assert_eq!(store.c.token.as_deref(), Some("s.logged-in"), "{want}");
        assert!(store.expires_at.is_some(), "{want}");
        assert_eq!(vault.lock().unwrap().seen, [want]);
    }
}

#[tokio::test]
async fn open_unwraps_an_approle_secret_id() {
    let (cfg, vault) = start(Vault {
        unwrap_status: 200,
        wraps_secret_id: true,
        ..Vault::default()
    })
    .await;
    let cfg = Config {
        token: None,
        wrapping_token: Some("wrapped".into()),
        login: Some(Login::AppRole {
            role_id: "role-fake".into(),
            secret_id: None,
        }),
        ..cfg
    };
    let store = Store::open(&cfg, "secret", "my-project").await.unwrap();
    assert_eq!(store.c.token.as_deref(), Some("s.logged-in"));
    assert_eq!(
        vault.lock().unwrap().seen,
        ["PUT /v1/sys/wrapping/unwrap", "POST /v1/auth/approle/login"]
    );
}

#[tokio::test]
async fn a_refused_login_says_so_without_the_credential() {
    let (cfg, _) = start(Vault::default()).await;
    let err = open_err(&Config {
        token: None,
        login: Some(Login::Password {
            username: "ana".into(),
            password: format!("{LOGIN_VALUE}-wrong"),
        }),
        ..cfg.clone()
    })
    .await;
    assert!(err.is(Kind::Denied));
    assert_eq!(
        err.to_string(),
        "log in (userpass): the vault refused the credentials"
    );
    let err = open_err(&Config {
        token: None,
        login: Some(Login::AppRole {
            role_id: "role-fake".into(),
            secret_id: None,
        }),
        ..cfg
    })
    .await
    .to_string();
    assert!(err.contains("AppRole needs BAO_SECRET_ID"), "{err}");
}

#[tokio::test]
async fn open_without_a_token() {
    let (cfg, _) = start(Vault::default()).await;
    let err = open_err(&Config { token: None, ..cfg }).await;
    assert_eq!(
        err.to_string(),
        "no token: set BAO_WRAPPING_TOKEN (preferred) or BAO_TOKEN, or run `keyholder-mcp setup` for a personal vault"
    );
}

#[tokio::test]
async fn open_sealed() {
    let (cfg, _) = start(Vault {
        unwrap_status: 503,
        sealed: true,
        ..Vault::default()
    })
    .await;
    let err = open_err(&wrapped(cfg)).await;
    assert!(err.is(Kind::Sealed), "{err}");
    assert!(
        !err.to_string().contains("already used"),
        "a sealed vault must not blame the token: {err}"
    );
}

#[tokio::test]
async fn open_refused_token() {
    let (cfg, _) = start(Vault {
        unwrap_status: 400,
        ..Vault::default()
    })
    .await;
    let err = open_err(&wrapped(cfg)).await;
    assert_eq!(
        err.to_string(),
        "unwrap token: vault returned HTTP 400 (already used or expired?)"
    );
}

#[tokio::test]
async fn open_unreachable() {
    // A port nothing listens on: bind, note the address, close.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let err = open_err(&wrapped(Config {
        addr: addr.clone(),
        ..Config::default()
    }))
    .await
    .to_string();
    assert!(
        err.starts_with(&format!("unwrap token: cannot reach the vault at {addr}: ")),
        "{err}"
    );
    assert!(
        !err.contains("/v1/") && !err.contains("already used") && !err.contains("BAO_CACERT"),
        "{err}"
    );
}

/// A vault whose certificate no trusted authority signed: the message says
/// what to set, without the request URL and without blaming the token.
#[tokio::test]
async fn open_untrusted_certificate() {
    let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let key =
        tokio_rustls::rustls::pki_types::PrivateKeyDer::try_from(cert.signing_key.serialize_der())
            .unwrap();
    let tls = tokio_rustls::rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("https://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            // The handshake fails on the client's side; nothing to answer.
            let _ = acceptor.accept(stream).await;
        }
    });
    let err = open_err(&wrapped(Config {
        addr,
        ..Config::default()
    }))
    .await
    .to_string();
    assert!(
        err.contains("set BAO_CACERT"),
        "want the BAO_CACERT hint: {err}"
    );
    assert!(
        !err.contains("/v1/") && !err.contains("already used"),
        "{err}"
    );
}

#[tokio::test]
async fn probe_reports_a_sealed_vault() {
    let (cfg, _) = start(Vault {
        sealed: true,
        ..Vault::default()
    })
    .await;
    let st = probe(&cfg, "/secret/", "my-project/").await;
    assert!(st.sealed && st.initialized);
    assert_eq!(
        (st.version.as_str(), st.addr.as_str()),
        ("2.7.1", cfg.addr.as_str())
    );
    assert_eq!(
        (st.mount.as_str(), st.scope.as_str()),
        ("secret", "my-project")
    );
    assert_eq!(st.policies, None);
}

#[tokio::test]
async fn status_reads_the_token() {
    let (cfg, _) = start(Vault::default()).await;
    let st = Store::open(&cfg, "secret", "my-project")
        .await
        .unwrap()
        .status()
        .await
        .unwrap();
    assert_eq!(st.ttl_seconds, 3555);
    assert_eq!(
        st.policies.as_deref(),
        Some(&["default".to_owned(), "my-project-read".to_owned()][..])
    );
    assert!(st.renewable && st.session_error.is_empty());
    let text = serde_json::to_string(&st).unwrap();
    assert!(
        !text.contains("s.session"),
        "the status must never carry the token: {text}"
    );
}

#[tokio::test]
async fn lists_names_and_resolves_values() {
    let (cfg, _) = start(Vault::default()).await;
    let store = Arc::new(Store::open(&cfg, "secret", "my-project").await.unwrap());
    let entries = store.list().await.unwrap();
    let refs: Vec<&str> = entries.iter().map(|e| e.reference.as_str()).collect();
    assert_eq!(
        refs,
        [
            "vault://my-project/dev/API_TOKEN",
            "vault://my-project/dev/PORT",
            "vault://my-project/nested/deep/K"
        ]
    );
    assert_eq!(entries[0].version, 3);
    assert!(
        !serde_json::to_string(&entries)
            .unwrap()
            .contains("tok-fake"),
        "a listing carried a value"
    );

    assert_eq!(
        store
            .resolve(&Ref::stored("my-project/dev", "API_TOKEN"))
            .await
            .unwrap(),
        "tok-fake"
    );
    assert!(
        store
            .resolve(&Ref::stored("my-project/dev", "MISSING"))
            .await
            .unwrap_err()
            .is(Kind::NotFound)
    );
    assert!(
        store
            .resolve(&Ref::stored("my-project/none", "K"))
            .await
            .unwrap_err()
            .is(Kind::NotFound)
    );
    assert_eq!(
        store
            .resolve(&Ref::stored("my-project/dev", "PORT"))
            .await
            .unwrap_err()
            .to_string(),
        "field PORT is not text"
    );
    let denied = store
        .resolve(&Ref::stored("my-project/forbidden", "K"))
        .await
        .unwrap_err();
    assert!(
        denied.is(Kind::Denied)
            && denied
                .to_string()
                .starts_with("read my-project/forbidden: access denied"),
        "{denied}"
    );
}

/// A project with nothing stored yet lists as empty; a listing the policy
/// refuses is still an error.
#[tokio::test]
async fn an_empty_project_lists_nothing() {
    let (cfg, _) = start(Vault::default()).await;
    let empty = Store::open(&cfg, "secret", "new-project").await.unwrap();
    assert_eq!(empty.list().await.unwrap(), []);
    let locked = Store::open(&cfg, "secret", "locked").await.unwrap();
    assert!(locked.list().await.unwrap_err().is(Kind::Denied));
}

/// The fields of one dynamic credential come from a single read, and the
/// lease it created is revoked when the run finishes.
#[tokio::test]
async fn dynamic_read_once_then_revoked() {
    let (cfg, vault) = start(Vault::default()).await;
    let store = Arc::new(Store::open(&cfg, "secret", "my-project").await.unwrap());
    let mut run = store.begin();
    assert_eq!(
        run.resolve(&Ref::dynamic("aws/creds/deploy", "access_key"))
            .await
            .unwrap(),
        "AKIAFAKE"
    );
    assert_eq!(
        run.resolve(&Ref::dynamic("aws/creds/deploy", "secret_key"))
            .await
            .unwrap(),
        "fake-secret"
    );
    assert_eq!(
        run.resolve(&Ref::dynamic("aws/creds/deploy", "ttl"))
            .await
            .unwrap(),
        "900"
    );
    assert!(
        run.resolve(&Ref::dynamic("aws/creds/deploy", "session_token"))
            .await
            .unwrap_err()
            .is(Kind::NotFound)
    );
    assert!(
        run.resolve(&Ref::dynamic("aws/creds/none", "access_key"))
            .await
            .unwrap_err()
            .is(Kind::NotFound)
    );
    assert_eq!(
        run.finish().await,
        ["revoked 1 dynamic credential lease(s) after the run"]
    );
    assert_eq!(
        run.finish().await,
        Vec::<String>::new(),
        "a second finish has nothing left to revoke"
    );
    let v = vault.lock().unwrap();
    assert_eq!(
        v.seen
            .iter()
            .filter(|r| r.as_str() == "GET /v1/aws/creds/deploy")
            .count(),
        1
    );
    assert_eq!(v.revoked, ["aws/creds/deploy/abc"]);
}

/// A value handed over with /kh goes to the token's cubbyhole, is listed by
/// reference only, resolves for the runner, and is gone once it expires.
#[tokio::test]
async fn temporary_value_round_trip() {
    let (cfg, vault) = start(Vault::default()).await;
    let store = Arc::new(Store::open(&cfg, "secret", "my-project").await.unwrap());
    assert_eq!(store.temporary().await.unwrap(), []);

    let reference = store
        .stash("typed-in-the-chat", Duration::from_secs(600))
        .await
        .unwrap();
    assert!(
        reference.is_temporary() && reference.path.len() == 8,
        "{reference}"
    );
    assert_eq!(
        crate::refs::parse(&reference.to_string()).unwrap(),
        reference
    );

    let listed = store.temporary().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].reference, reference.to_string());
    assert!((590..=600).contains(&listed[0].expires_in_seconds));
    assert!(
        !serde_json::to_string(&listed)
            .unwrap()
            .contains("typed-in-the-chat"),
        "a listing carried a value"
    );

    assert_eq!(
        store.begin().resolve(&reference).await.unwrap(),
        "typed-in-the-chat"
    );
    assert!(
        store
            .begin()
            .resolve(&Ref::temporary("nope2345"))
            .await
            .unwrap_err()
            .is(Kind::NotFound)
    );

    // Past its time: refused, and removed from the vault.
    vault
        .lock()
        .unwrap()
        .cubbyhole
        .get_mut(&reference.path)
        .unwrap()["expires"] = json!(1);
    let expired = store.begin().resolve(&reference).await.unwrap_err();
    assert!(
        expired.is(Kind::NotFound) && expired.to_string().contains("expired"),
        "{expired}"
    );
    assert!(
        vault.lock().unwrap().cubbyhole.is_empty(),
        "an expired value stayed in the vault"
    );
    assert_eq!(store.temporary().await.unwrap(), []);
}

#[tokio::test]
async fn temporary_values_are_capped() {
    let (cfg, vault) = start(Vault::default()).await;
    let store = Store::open(&cfg, "secret", "my-project").await.unwrap();
    for i in 0..MAX_TEMP {
        vault
            .lock()
            .unwrap()
            .cubbyhole
            .insert(format!("id{i}"), json!({"value": "v", "expires": u64::MAX}));
    }
    let err = store
        .stash("one-more", Duration::from_secs(60))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("already holds 50"), "{err}");
    assert!(
        !err.contains("one-more"),
        "the error repeated the value: {err}"
    );
}

/// A session token without the default policy cannot use its cubbyhole; the
/// message says what the administrator must change.
#[tokio::test]
async fn temporary_value_without_cubbyhole_access() {
    let (cfg, _) = start(Vault {
        deny_cubbyhole: true,
        ..Vault::default()
    })
    .await;
    let store = Store::open(&cfg, "secret", "my-project").await.unwrap();
    let err = store
        .stash("typed-in-the-chat", Duration::from_secs(60))
        .await
        .unwrap_err();
    assert!(
        err.is(Kind::Denied) && err.to_string().contains("cubbyhole/keyholder/*"),
        "{err}"
    );
    assert!(
        !err.to_string().contains("typed-in-the-chat"),
        "the error repeated the value: {err}"
    );
}

#[test]
fn ids_are_references() {
    let a = new_id().unwrap();
    assert_eq!(a.len(), 8);
    assert!(crate::refs::parse(&format!("kh://{a}")).is_ok(), "{a}");
    assert_ne!(a, new_id().unwrap());
}

#[test]
fn loopback_addresses() {
    for addr in [
        "http://127.0.0.1:8200",
        "https://localhost:8200/",
        "https://[::1]:8200",
    ] {
        assert!(is_loopback(addr), "{addr}");
    }
    assert!(!is_loopback("https://vault.example.com:8200"));
}

/// A reference with parameters writes to the path, once per run, and both
/// fields come from that one answer.
#[tokio::test]
async fn dynamic_with_parameters_asks_the_engine_once() {
    let (cfg, vault) = start(Vault::default()).await;
    let store = Arc::new(Store::open(&cfg, "secret", "my-project").await.unwrap());
    let mut run = store.begin();
    let field = |name: &str| {
        crate::refs::parse(&format!(
            "bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#{name}"
        ))
        .unwrap()
    };
    assert_eq!(
        run.resolve(&field("certificate")).await.unwrap(),
        "CERT for svc.example.test"
    );
    assert_eq!(
        run.resolve(&field("private_key")).await.unwrap(),
        "KEY-fake"
    );
    // Other parameters are another request.
    let other =
        crate::refs::parse("bao://pki/issue/agent?common_name=other.example.test#certificate")
            .unwrap();
    assert_eq!(
        run.resolve(&other).await.unwrap(),
        "CERT for other.example.test"
    );
    let posts = vault
        .lock()
        .unwrap()
        .seen
        .iter()
        .filter(|line| *line == "POST /v1/pki/issue/agent")
        .count();
    assert_eq!(posts, 2);
    let notes = run.finish().await;
    assert_eq!(
        notes,
        ["revoked 2 dynamic credential lease(s) after the run"]
    );
}
