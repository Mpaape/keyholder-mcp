//! Talks to OpenBao: opens the session, resolves references in KV v2, lists
//! names, reports status and keeps the session's temporary values. Nothing
//! here returns values to the MCP layer except the resolve functions, which
//! only the runner and `exec` call.

use std::collections::HashMap;
use std::error::Error as StdError;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

use crate::clock;
use crate::error::{Error, Kind, Result};
use crate::refs::{Ref, RefKind};

mod admin;

/// Wrapped, single-use token; preferred.
pub const ENV_WRAPPING_TOKEN: &str = "BAO_WRAPPING_TOKEN";
/// Plain token; accepted for local testing.
pub const ENV_TOKEN: &str = "BAO_TOKEN";

/// Variables that carry a vault token or what logs in for one. `main`
/// removes them from this process's environment before anything else starts.
pub const TOKEN_VARS: [&str; 10] = [
    ENV_WRAPPING_TOKEN,
    ENV_TOKEN,
    "VAULT_TOKEN",
    "VAULT_WRAPPING_TOKEN",
    "BAO_SECRET_ID",
    "VAULT_SECRET_ID",
    "BAO_PASSWORD",
    "VAULT_PASSWORD",
    "BAO_JWT",
    "VAULT_JWT",
];

/// A way to log in to the vault, for a session token of this process's own.
#[derive(Clone)]
pub enum Login {
    /// AppRole: the role's id and its secret id. Without a secret id, the
    /// wrapping token is taken as a wrapped one.
    AppRole {
        role_id: String,
        secret_id: Option<String>,
    },
    /// A user and a password: the userpass method, or LDAP on its mount.
    Password { username: String, password: String },
    /// A signed token the vault can verify: a JWT role, or a Kubernetes
    /// service account on its mount.
    Jwt { role: String, jwt: String },
    /// The TLS client certificate of the connection itself.
    Cert { name: Option<String> },
}

impl Login {
    /// The auth mount each method has unless the operator names another.
    fn default_mount(&self) -> &'static str {
        match self {
            Login::AppRole { .. } => "approle",
            Login::Password { .. } => "userpass",
            Login::Jwt { .. } => "jwt",
            Login::Cert { .. } => "cert",
        }
    }
}

const DENIED: &str = "access denied by the vault: token expired or revoked, or the policy does not allow this path; renew access outside the chat";
const NOT_FOUND: &str = "reference not found";
const SEALED: &str = "the vault is sealed: an administrator must unseal it (bao operator unseal), then restart this server; the wrapped token was not used";

/// Where the session's temporary values live: the token's own cubbyhole,
/// which no other token can read and which is destroyed with the token.
const TEMP_PREFIX: &str = "cubbyhole/keyholder";

/// How to reach the vault. Read from the same variables as the `bao` CLI,
/// each with its `VAULT_` spelling as a fallback.
#[derive(Clone)]
pub struct Config {
    pub addr: String,
    pub token: Option<String>,
    pub wrapping_token: Option<String>,
    /// A login method, used instead of a ready token.
    pub login: Option<Login>,
    /// The auth mount of the login method, when it is not the default one.
    pub auth_mount: Option<String>,
    pub namespace: Option<String>,
    pub ca_cert: Option<PathBuf>,
    pub ca_path: Option<PathBuf>,
    pub client_cert: Option<PathBuf>,
    pub client_key: Option<PathBuf>,
    pub skip_verify: bool,
    pub timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            addr: "https://127.0.0.1:8200".into(),
            token: None,
            wrapping_token: None,
            login: None,
            auth_mount: None,
            namespace: None,
            ca_cert: None,
            ca_path: None,
            client_cert: None,
            client_key: None,
            skip_verify: false,
            timeout: Duration::from_secs(60),
        }
    }
}

impl Config {
    /// Reads `BAO_ADDR`, `BAO_TOKEN`, `BAO_WRAPPING_TOKEN`, `BAO_NAMESPACE`,
    /// `BAO_CACERT`, `BAO_CAPATH`, `BAO_CLIENT_CERT`, `BAO_CLIENT_KEY`,
    /// `BAO_SKIP_VERIFY` and `BAO_CLIENT_TIMEOUT`.
    pub fn from_env() -> Self {
        let var = |name: &str| {
            ["BAO_", "VAULT_"]
                .iter()
                .filter_map(|prefix| std::env::var(format!("{prefix}{name}")).ok())
                .map(|v| v.trim().to_owned())
                .find(|v| !v.is_empty())
        };
        let mut c = Self::default();
        if let Some(addr) = var("ADDR") {
            c.addr = addr;
        }
        c.token = var("TOKEN");
        c.wrapping_token = var("WRAPPING_TOKEN");
        c.auth_mount = var("AUTH_MOUNT");
        // A token in a file: what a platform mounts into the process, such
        // as a Kubernetes service-account token.
        let jwt = var("JWT").or_else(|| {
            var("JWT_FILE")
                .and_then(|path| std::fs::read_to_string(path).ok())
                .map(|text| text.trim().to_owned())
        });
        c.login = if let Some(role_id) = var("ROLE_ID") {
            Some(Login::AppRole {
                role_id,
                secret_id: var("SECRET_ID"),
            })
        } else if let (Some(username), Some(password)) = (var("USERNAME"), var("PASSWORD")) {
            Some(Login::Password { username, password })
        } else if let (Some(role), Some(jwt)) = (var("ROLE"), jwt) {
            Some(Login::Jwt { role, jwt })
        } else if var("AUTH_METHOD").as_deref() == Some("cert") {
            Some(Login::Cert { name: var("ROLE") })
        } else {
            None
        };
        c.namespace = var("NAMESPACE");
        c.ca_cert = var("CACERT").map(PathBuf::from);
        c.ca_path = var("CAPATH").map(PathBuf::from);
        c.client_cert = var("CLIENT_CERT").map(PathBuf::from);
        c.client_key = var("CLIENT_KEY").map(PathBuf::from);
        c.skip_verify = var("SKIP_VERIFY")
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "t" | "true"));
        if let Some(t) = var("CLIENT_TIMEOUT") {
            // The bao CLI accepts seconds as a bare number too.
            let parsed =
                clock::parse_duration(&t).or_else(|| t.parse().ok().map(Duration::from_secs));
            if let Some(d) = parsed {
                c.timeout = d;
            }
        }
        c
    }
}

/// A failed call: the vault answered with an error status, or it could not
/// be reached at all.
enum CallError {
    Status(u16),
    Transport(String),
}

struct Client {
    http: reqwest::Client,
    addr: String,
    namespace: Option<String>,
    token: Option<String>,
}

impl Client {
    fn new(cfg: &Config) -> Result<Self> {
        let addr = cfg.addr.trim_end_matches('/').to_owned();
        let fail = |what: &str, e: &dyn std::fmt::Display| {
            Error::other(format!("OpenBao client: {what}: {e}"))
        };

        let mut b = reqwest::Client::builder()
            .timeout(cfg.timeout)
            .user_agent(concat!("keyholder-mcp/", env!("CARGO_PKG_VERSION")));
        if is_loopback(&addr) {
            // A local vault is never reached through a proxy from the environment.
            b = b.no_proxy();
        }
        let mut roots = Vec::new();
        if let Some(path) = &cfg.ca_cert {
            let pem = std::fs::read(path).map_err(|e| fail("read BAO_CACERT", &e))?;
            roots.extend(
                reqwest::Certificate::from_pem_bundle(&pem)
                    .map_err(|e| fail("parse BAO_CACERT", &e))?,
            );
        }
        if let Some(dir) = &cfg.ca_path {
            for entry in std::fs::read_dir(dir)
                .map_err(|e| fail("read BAO_CAPATH", &e))?
                .flatten()
            {
                if let Ok(pem) = std::fs::read(entry.path()) {
                    roots.extend(reqwest::Certificate::from_pem_bundle(&pem).unwrap_or_default());
                }
            }
        }
        if !roots.is_empty() {
            // As with the bao CLI: a given CA replaces the system's.
            b = b.tls_certs_only(roots);
        }
        if let (Some(cert), Some(key)) = (&cfg.client_cert, &cfg.client_key) {
            let mut pem = std::fs::read(cert).map_err(|e| fail("read BAO_CLIENT_CERT", &e))?;
            pem.push(b'\n');
            pem.extend(std::fs::read(key).map_err(|e| fail("read BAO_CLIENT_KEY", &e))?);
            b = b.identity(
                reqwest::Identity::from_pem(&pem).map_err(|e| fail("client certificate", &e))?,
            );
        }
        if cfg.skip_verify {
            b = b.tls_danger_accept_invalid_certs(true);
        }
        let http = b.build().map_err(|e| fail("build", &e.without_url()))?;
        Ok(Self {
            http,
            addr,
            namespace: cfg.namespace.clone(),
            token: None,
        })
    }

    /// One request under `/v1/`. Returns the status and the JSON body, if
    /// there is one, for every status the vault answers with.
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> std::result::Result<(u16, Value), CallError> {
        let mut req = self
            .http
            .request(method, format!("{}/v1/{path}", self.addr))
            .header("X-Vault-Request", "true");
        if let Some(token) = &self.token {
            req = req.header("X-Vault-Token", token);
        }
        if let Some(ns) = &self.namespace {
            req = req.header("X-Vault-Namespace", ns);
        }
        if let Some(body) = body {
            req = req.json(body);
        }
        let transport =
            |e: reqwest::Error| CallError::Transport(unreachable(&self.addr, &e.without_url()));
        let resp = req.send().await.map_err(transport)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(transport)?;
        Ok((
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    /// A POST whose answer the vault wraps for `wrap_ttl`.
    async fn send_wrapped(
        &self,
        path: &str,
        body: &Value,
        wrap_ttl: &str,
    ) -> std::result::Result<(u16, Value), CallError> {
        let mut req = self
            .http
            .post(format!("{}/v1/{path}", self.addr))
            .header("X-Vault-Request", "true")
            .header("X-Vault-Wrap-TTL", wrap_ttl)
            .json(body);
        if let Some(token) = &self.token {
            req = req.header("X-Vault-Token", token);
        }
        if let Some(ns) = &self.namespace {
            req = req.header("X-Vault-Namespace", ns);
        }
        let transport =
            |e: reqwest::Error| CallError::Transport(unreachable(&self.addr, &e.without_url()));
        let resp = req.send().await.map_err(transport)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(transport)?;
        Ok((
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    /// Like `send`, with an error status turned into an error.
    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> std::result::Result<Value, CallError> {
        match self.send(method, path, body).await? {
            (status, _) if status >= 400 => Err(CallError::Status(status)),
            (_, json) => Ok(json),
        }
    }

    /// A read where "not there" is an answer, not a failure.
    async fn read(&self, path: &str) -> std::result::Result<Option<Value>, CallError> {
        match self.call(Method::GET, path, None).await {
            Ok(json) => Ok(Some(json)),
            Err(CallError::Status(404)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The unauthenticated health endpoint, asked to answer with a success
    /// code whatever the state, so a sealed vault still reports itself.
    async fn health(&self) -> std::result::Result<Value, CallError> {
        let path = "sys/health?standbyok=true&perfstandbyok=true&sealedcode=299&uninitcode=299&drsecondarycode=299";
        self.call(Method::GET, path, None).await
    }
}

fn is_loopback(addr: &str) -> bool {
    let host = addr.split_once("://").map_or(addr, |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or(host);
    host.starts_with("127.") || host.starts_with("localhost") || host.starts_with("[::1]")
}

/// Describes a transport failure without the request URL, with a hint when
/// the vault's certificate is not trusted.
fn unreachable(addr: &str, err: &(dyn StdError + 'static)) -> String {
    // The outer errors only say "error sending request"; the cause is at the
    // end of the chain.
    let mut chain = Vec::new();
    let mut cur = Some(err);
    while let Some(e) = cur {
        chain.push(e);
        cur = e.source();
    }
    let untrusted = chain.iter().any(|e| {
        let text = format!("{e:?} {e}");
        text.contains("UnknownIssuer")
            || text.contains("InvalidCertificate")
            || text.contains("certificate")
    });
    if untrusted {
        return format!(
            "cannot reach the vault at {addr}: its certificate is not trusted; set BAO_CACERT to the CA certificate that signed the vault's certificate"
        );
    }
    let cause = chain.last().map(|e| e.to_string()).unwrap_or_default();
    format!("cannot reach the vault at {addr}: {cause}")
}

/// Turns a failed call into a short message, without the URL or the response
/// body.
fn clean_err(what: &str, err: CallError) -> Error {
    match err {
        CallError::Status(403) => Error::new(Kind::Denied, format!("{what}: {DENIED}")),
        CallError::Status(code) => Error::other(format!("{what}: vault returned HTTP {code}")),
        CallError::Transport(msg) => Error::other(format!("{what}: {msg}")),
    }
}

fn not_found() -> Error {
    Error::new(Kind::NotFound, NOT_FOUND)
}

/// The open session with OpenBao.
pub struct Store {
    c: Client,
    mount: String,
    scope: String,
    /// The local expiry estimate taken from the unwrap response. `None` when
    /// the token came from `BAO_TOKEN`.
    expires_at: Option<SystemTime>,
}

/// Describes a reference without its value.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub version: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A temporary value of this session, without the value.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TempEntry {
    #[serde(rename = "ref")]
    pub reference: String,
    pub expires_in_seconds: u64,
}

/// Caps the listing so a whole KV is never walked.
pub const MAX_ENTRIES: usize = 500;

/// How many temporary values one session may hold.
pub const MAX_TEMP: usize = 50;

/// Summarizes the vault and the session, without the token or accessor.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub addr: String,
    pub initialized: bool,
    pub sealed: bool,
    #[serde(rename = "server_version")]
    pub version: String,
    #[serde(rename = "kv_mount")]
    pub mount: String,
    pub scope: String,
    #[serde(rename = "token_ttl_seconds")]
    pub ttl_seconds: u64,
    #[serde(rename = "token_expire_time", skip_serializing_if = "String::is_empty")]
    pub expire_time: String,
    #[serde(rename = "token_renewable")]
    pub renewable: bool,
    #[serde(rename = "token_policies")]
    pub policies: Option<Vec<String>>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub session_error: String,
}

impl Status {
    fn health(&mut self, h: &Value) {
        self.initialized = h["initialized"].as_bool().unwrap_or(false);
        self.sealed = h["sealed"].as_bool().unwrap_or(false);
        self.version = h["version"].as_str().unwrap_or_default().to_owned();
    }
}

/// Reports the vault's state without a session, from the unauthenticated
/// `sys/health`, so `keyholder_status` can say whether the vault is sealed
/// even when the session could not be opened.
pub async fn probe(cfg: &Config, mount: &str, scope: &str) -> Status {
    let mut st = Status {
        addr: cfg.addr.trim_end_matches('/').to_owned(),
        mount: mount.trim_matches('/').to_owned(),
        scope: scope.trim_matches('/').to_owned(),
        ..Status::default()
    };
    if let Ok(c) = Client::new(cfg)
        && let Ok(h) = c.health().await
    {
        st.health(&h);
    }
    st
}

impl Store {
    /// Creates the client and unwraps the token when a wrapped one is given.
    /// The caller removes the token variables from the process environment
    /// ([`TOKEN_VARS`]) so nothing started below inherits them.
    pub async fn open(cfg: &Config, mount: &str, scope: &str) -> Result<Self> {
        let mut c = Client::new(cfg)?;
        let mut expires_at = None;
        if let Some(login) = &cfg.login {
            expires_at = log_in(&mut c, login, cfg).await?;
            return Ok(Self {
                c,
                mount: mount.trim_matches('/').to_owned(),
                scope: scope.trim_matches('/').to_owned(),
                expires_at,
            });
        }
        match (&cfg.wrapping_token, &cfg.token) {
            (Some(wrapped), _) => {
                // The wrapped token authenticates its own unwrap.
                c.token = Some(wrapped.clone());
                let sec = match c.call(Method::PUT, "sys/wrapping/unwrap", None).await {
                    Ok(sec) => sec,
                    Err(e) => return Err(unwrap_err(&c, e).await),
                };
                let auth = &sec["auth"];
                let token = auth["client_token"].as_str().filter(|t| !t.is_empty());
                let Some(token) = token else {
                    return Err(Error::other(
                        "the wrapped token does not contain a client token",
                    ));
                };
                c.token = Some(token.to_owned());
                if let Some(secs) = auth["lease_duration"].as_u64().filter(|s| *s > 0) {
                    expires_at = Some(SystemTime::now() + Duration::from_secs(secs));
                }
            }
            (None, Some(token)) => c.token = Some(token.clone()),
            (None, None) => {
                return Err(Error::other(format!(
                    "no token: set {ENV_WRAPPING_TOKEN} (preferred) or {ENV_TOKEN}, or run `keyholder-mcp setup` for a personal vault"
                )));
            }
        }
        Ok(Self {
            c,
            mount: mount.trim_matches('/').to_owned(),
            scope: scope.trim_matches('/').to_owned(),
            expires_at,
        })
    }

    /// Reads the secret field from KV v2. Only the runner should call it.
    pub async fn resolve(&self, r: &Ref) -> Result<String> {
        let (data, _) = self.kv_get(&r.path).await?.ok_or_else(not_found)?;
        match data.get(&r.key) {
            None => Err(not_found()),
            Some(Value::String(s)) => Ok(s.clone()),
            Some(_) => Err(Error::other(format!("field {} is not text", r.key))),
        }
    }

    /// The fields and the version of a KV v2 secret; `None` when it does not
    /// exist or its current version was deleted.
    async fn kv_get(&self, path: &str) -> Result<Option<(serde_json::Map<String, Value>, u64)>> {
        let sec = self
            .c
            .read(&format!("{}/data/{path}", self.mount))
            .await
            .map_err(|e| clean_err(&format!("read {path}"), e))?;
        let Some(sec) = sec else { return Ok(None) };
        let Some(data) = sec["data"]["data"].as_object() else {
            return Ok(None);
        };
        Ok(Some((
            data.clone(),
            sec["data"]["metadata"]["version"].as_u64().unwrap_or(0),
        )))
    }

    /// Walks the scope and returns the references (path and field name). It
    /// reads the secrets to learn the field names but discards the values.
    pub async fn list(&self) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let start = if self.scope.is_empty() {
            String::new()
        } else {
            format!("{}/", self.scope)
        };
        let mut pending = vec![start];
        while let Some(prefix) = pending.pop() {
            if out.len() >= MAX_ENTRIES {
                break;
            }
            let listing = self
                .c
                .read(&format!("{}/metadata/{prefix}?list=true", self.mount))
                .await
                .map_err(|e| clean_err(&format!("list {prefix}"), e))?;
            let Some(keys) = listing.as_ref().and_then(|l| l["data"]["keys"].as_array()) else {
                // Nothing is listed under it: it may be a leaf secret (the
                // scope points straight at it), or a project with nothing
                // stored yet, whose own path the policy does not let us read.
                match self
                    .add_secret(prefix.trim_end_matches('/'), &mut out)
                    .await
                {
                    Err(e) if !e.is(Kind::Denied) => return Err(e),
                    _ => continue,
                }
            };
            for name in keys.iter().filter_map(Value::as_str) {
                if name.ends_with('/') {
                    pending.push(format!("{prefix}{name}"));
                } else {
                    self.add_secret(&format!("{prefix}{name}"), &mut out)
                        .await?;
                }
            }
        }
        out.sort_by(|a, b| a.reference.cmp(&b.reference));
        Ok(out)
    }

    async fn add_secret(&self, path: &str, out: &mut Vec<Entry>) -> Result<()> {
        if path.is_empty() {
            return Ok(());
        }
        let Some((data, version)) = self.kv_get(path).await? else {
            return Ok(());
        };
        for key in data.keys().take(MAX_ENTRIES.saturating_sub(out.len())) {
            out.push(Entry {
                reference: Ref::stored(path, key).to_string(),
                version,
            });
        }
        Ok(())
    }

    /// Queries `sys/health` and the token itself.
    pub async fn status(&self) -> Result<Status> {
        let mut st = Status {
            addr: self.c.addr.clone(),
            mount: self.mount.clone(),
            scope: self.scope.clone(),
            ..Status::default()
        };
        let h = self
            .c
            .health()
            .await
            .map_err(|e| clean_err("sys/health", e))?;
        st.health(&h);

        let lookup = match self
            .c
            .call(Method::GET, "auth/token/lookup-self", None)
            .await
        {
            Ok(sec) => sec,
            Err(e) => {
                // Without lookup-self, fall back to the local estimate from the unwrap.
                let now = SystemTime::now();
                st.session_error = match self.expires_at {
                    Some(at) if now > at => "token expired; renew access outside the chat".into(),
                    Some(at) => {
                        st.ttl_seconds = at.duration_since(now).map(|d| d.as_secs()).unwrap_or(0);
                        st.expire_time = clock::rfc3339(clock::unix(at));
                        "the policy does not allow auth/token/lookup-self; TTL estimated locally"
                            .into()
                    }
                    None => clean_err("look up token", e).to_string(),
                };
                return Ok(st);
            }
        };
        let data = &lookup["data"];
        st.ttl_seconds = data["ttl"].as_u64().unwrap_or(0);
        st.expire_time = data["expire_time"].as_str().unwrap_or_default().to_owned();
        st.renewable = data["renewable"].as_bool().unwrap_or(false);
        let names = |field: &str| {
            data[field]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let mut policies = names("policies");
        policies.extend(names("identity_policies"));
        st.policies = Some(policies);
        Ok(st)
    }

    /// Keeps a value the user handed over in the chat, for `ttl`, in the
    /// session token's cubbyhole, and returns its reference. The value is
    /// written once and only read back by the runner.
    pub async fn stash(&self, value: &str, ttl: Duration) -> Result<Ref> {
        const WHAT: &str = "keep temporary value";
        if self.temp_ids().await?.len() >= MAX_TEMP {
            return Err(Error::other(format!(
                "{WHAT}: this session already holds {MAX_TEMP}; let some expire first"
            )));
        }
        let id = new_id()?;
        let body = json!({ "value": value, "expires": clock::unix_now() + ttl.as_secs() });
        self.c
            .call(Method::POST, &format!("{TEMP_PREFIX}/{id}"), Some(&body))
            .await
            .map_err(|e| temp_err(WHAT, e))?;
        Ok(Ref::temporary(id))
    }

    /// Reads a temporary value. One past its time is deleted and reported as
    /// not found.
    async fn temp_value(&self, id: &str) -> Result<String> {
        let what = format!("read kh://{id}");
        let sec = self
            .c
            .read(&format!("{TEMP_PREFIX}/{id}"))
            .await
            .map_err(|e| temp_err(&what, e))?;
        let data = sec.as_ref().map(|s| &s["data"]).ok_or_else(not_found)?;
        if data["expires"].as_u64().unwrap_or(0) <= clock::unix_now() {
            self.forget(id).await;
            return Err(Error::new(
                Kind::NotFound,
                "this temporary value expired; the user must give it again with /kh",
            ));
        }
        data["value"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(not_found)
    }

    async fn temp_ids(&self) -> Result<Vec<String>> {
        let listing = self
            .c
            .read(&format!("{TEMP_PREFIX}?list=true"))
            .await
            .map_err(|e| temp_err("list temporary values", e))?;
        let keys = listing.as_ref().and_then(|l| l["data"]["keys"].as_array());
        Ok(keys
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|k| !k.ends_with('/'))
            .map(str::to_owned)
            .collect())
    }

    /// The session's temporary values, by reference, never by value. Expired
    /// ones are deleted on the way.
    pub async fn temporary(&self) -> Result<Vec<TempEntry>> {
        let now = clock::unix_now();
        let mut out = Vec::new();
        for id in self.temp_ids().await? {
            let sec = self
                .c
                .read(&format!("{TEMP_PREFIX}/{id}"))
                .await
                .map_err(|e| temp_err("list temporary values", e))?;
            let expires = sec
                .map(|s| s["data"]["expires"].as_u64().unwrap_or(0))
                .unwrap_or(0);
            if expires <= now {
                self.forget(&id).await;
                continue;
            }
            out.push(TempEntry {
                reference: Ref::temporary(id).to_string(),
                expires_in_seconds: expires - now,
            });
        }
        out.sort_by(|a, b| a.reference.cmp(&b.reference));
        Ok(out)
    }

    /// Deletes a temporary value. Best effort: what is left behind is
    /// unreadable by any other token and goes when this one does.
    pub async fn forget(&self, id: &str) {
        let _ = self
            .c
            .call(Method::DELETE, &format!("{TEMP_PREFIX}/{id}"), None)
            .await;
    }

    /// Opens a run.
    pub fn begin(self: &Arc<Self>) -> Run {
        Run {
            s: Arc::clone(self),
            dynamic: HashMap::new(),
            leases: Vec::new(),
        }
    }
}

/// Logs in with the method the operator configured and keeps the token the
/// vault answers with. Returns when that token expires, if the vault says.
async fn log_in(c: &mut Client, login: &Login, cfg: &Config) -> Result<Option<SystemTime>> {
    let mount = cfg
        .auth_mount
        .as_deref()
        .unwrap_or(login.default_mount())
        .trim_matches('/');
    crate::refs::valid_path(mount).map_err(|e| e.context("BAO_AUTH_MOUNT"))?;
    let what = format!("log in ({mount})");
    let (path, body) = match login {
        Login::AppRole { role_id, secret_id } => {
            let secret_id = match (secret_id, &cfg.wrapping_token) {
                (Some(secret_id), _) => secret_id.clone(),
                // The secret id arrives wrapped: single use, like a wrapped token.
                (None, Some(wrapped)) => {
                    c.token = Some(wrapped.clone());
                    let unwrapped = c.call(Method::PUT, "sys/wrapping/unwrap", None).await;
                    c.token = None;
                    let sec = match unwrapped {
                        Ok(sec) => sec,
                        Err(e) => return Err(unwrap_err(c, e).await),
                    };
                    sec["data"]["secret_id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            Error::other("the wrapped value does not contain an AppRole secret id")
                        })?
                        .to_owned()
                }
                (None, None) => {
                    return Err(Error::other(format!(
                        "{what}: AppRole needs BAO_SECRET_ID, or {ENV_WRAPPING_TOKEN} holding a wrapped secret id"
                    )));
                }
            };
            (
                format!("auth/{mount}/login"),
                json!({ "role_id": role_id, "secret_id": secret_id }),
            )
        }
        Login::Password { username, password } => {
            crate::refs::valid_key(username).map_err(|e| e.context("BAO_USERNAME"))?;
            (
                format!("auth/{mount}/login/{username}"),
                json!({ "password": password }),
            )
        }
        Login::Jwt { role, jwt } => (
            format!("auth/{mount}/login"),
            json!({ "role": role, "jwt": jwt }),
        ),
        Login::Cert { name } => (
            format!("auth/{mount}/login"),
            match name {
                Some(name) => json!({ "name": name }),
                None => json!({}),
            },
        ),
    };
    let sec = c
        .call(Method::POST, &path, Some(&body))
        .await
        .map_err(|e| {
            let e = match e {
                // The vault answers 400 to a wrong credential on these paths.
                CallError::Status(400) => Error::new(
                    Kind::Denied,
                    format!("{what}: the vault refused the credentials"),
                ),
                other => clean_err(&what, other),
            };
            Error::new(e.kind(), e.to_string())
        })?;
    let auth = &sec["auth"];
    let Some(token) = auth["client_token"].as_str().filter(|t| !t.is_empty()) else {
        return Err(Error::other(format!(
            "{what}: the vault's answer has no token"
        )));
    };
    c.token = Some(token.to_owned());
    Ok(auth["lease_duration"]
        .as_u64()
        .filter(|secs| *secs > 0)
        .map(|secs| SystemTime::now() + Duration::from_secs(secs)))
}

/// A cubbyhole failure, with what the administrator must change when the
/// session token is not allowed to use its own cubbyhole.
fn temp_err(what: &str, err: CallError) -> Error {
    match err {
        CallError::Status(403) => Error::new(
            Kind::Denied,
            format!(
                "{what}: the session token cannot use its cubbyhole; it needs OpenBao's default policy, or create, update, read, list and delete on {TEMP_PREFIX}/*"
            ),
        ),
        other => clean_err(what, other),
    }
}

/// Eight characters from the operating system's generator, in an alphabet
/// without look-alikes.
fn new_id() -> Result<String> {
    const ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| Error::other(format!("random id: {e}")))?;
    Ok(bytes
        .iter()
        .map(|b| ALPHABET[usize::from(b & 31)] as char)
        .collect())
}

/// Explains why a wrapped token could not be opened: a sealed vault, a vault
/// that cannot be reached (TLS, network), or a token the vault refused
/// (already used or expired).
async fn unwrap_err(c: &Client, err: CallError) -> Error {
    const WHAT: &str = "unwrap token";
    match err {
        CallError::Transport(msg) => Error::other(format!("{WHAT}: {msg}")),
        CallError::Status(503) if matches!(c.send(Method::GET, "sys/seal-status", None).await, Ok((_, s)) if s["sealed"] == true) => {
            Error::new(Kind::Sealed, format!("{WHAT}: {SEALED}"))
        }
        other => {
            let e = clean_err(WHAT, other);
            Error::new(e.kind(), format!("{e} (already used or expired?)"))
        }
    }
}

/// Resolves the references of one command run. Dynamic paths are read at
/// most once per run, so the fields of one AWS credential come from the same
/// lease; `finish` revokes every lease the run created.
pub struct Run {
    s: Arc<Store>,
    dynamic: HashMap<String, Value>,
    leases: Vec<(String, String)>, // (lease id, path)
}

impl Run {
    /// Returns a `vault://` value from the KV, a `bao://` field from a
    /// dynamic read of its path, or a `kh://` temporary value.
    pub async fn resolve(&mut self, r: &Ref) -> Result<String> {
        match r.kind {
            RefKind::Stored => return self.s.resolve(r).await,
            RefKind::Temporary => return self.s.temp_value(&r.path).await,
            RefKind::External => {
                return Err(Error::new(
                    Kind::Invalid,
                    "an ext:// reference is resolved by its provider, not by the vault",
                ));
            }
            RefKind::Dynamic => {}
        }
        // One request per path and parameters, so the fields of one answer
        // belong together: a certificate and its private key.
        let source = r.source();
        if !self.dynamic.contains_key(&source) {
            let sec = if r.params.is_empty() {
                self.s
                    .c
                    .read(&r.path)
                    .await
                    .map_err(|e| clean_err(&format!("read {}", r.path), e))?
                    .ok_or_else(not_found)?
            } else {
                // With parameters the engine is asked to make the secret.
                let body: serde_json::Map<String, Value> = r
                    .params
                    .iter()
                    .map(|(name, value)| (name.clone(), Value::String(value.clone())))
                    .collect();
                self.s
                    .c
                    .call(Method::POST, &r.path, Some(&Value::Object(body)))
                    .await
                    .map_err(|e| match e {
                        CallError::Status(404) => not_found(),
                        other => clean_err(&format!("write {}", r.path), other),
                    })?
            };
            if let Some(lease) = sec["lease_id"].as_str().filter(|l| !l.is_empty()) {
                self.leases.push((lease.to_owned(), r.path.clone()));
            }
            self.dynamic.insert(source.clone(), sec["data"].clone());
        }
        match &self.dynamic[&source][&r.key] {
            Value::String(s) if !s.is_empty() => Ok(s.clone()),
            Value::String(_) | Value::Null => Err(not_found()),
            v @ (Value::Bool(_) | Value::Number(_)) => Ok(v.to_string()),
            _ => Err(Error::other(format!("field {} is not text", r.key))),
        }
    }

    /// Revokes the leases the run created, so a dynamic credential lives
    /// only as long as the command. A lease that cannot be revoked still
    /// expires at its TTL; the note says so.
    pub async fn finish(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        let mut revoked = 0;
        for (id, path) in std::mem::take(&mut self.leases) {
            match self
                .s
                .c
                .call(
                    Method::PUT,
                    "sys/leases/revoke",
                    Some(&json!({ "lease_id": id })),
                )
                .await
            {
                Ok(_) => revoked += 1,
                Err(e) => notes.push(format!(
                    "could not revoke the credential from {path} ({}); it expires with its lease",
                    clean_err("revoke", e)
                )),
            }
        }
        if revoked > 0 {
            notes.insert(
                0,
                format!("revoked {revoked} dynamic credential lease(s) after the run"),
            );
        }
        notes
    }
}

#[cfg(test)]
pub(crate) mod tests;
