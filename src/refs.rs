//! References and their `{{...}}` placeholders.
//!
//! A `vault://` reference points at one field of a stored secret in the KV:
//!
//! ```text
//! vault://my-project/dev/API_TOKEN
//!         └──── path ───┘ └─ key ─┘
//! ```
//!
//! A `bao://` reference points at one field of a dynamic secret: an OpenBao
//! path read when the command runs, such as AWS credentials:
//!
//! ```text
//! bao://aws/creds/deploy#access_key
//!       └─── path ────┘ └── key ─┘
//! ```
//!
//! Some engines create the secret from what is asked: a certificate for a
//! name, a credential with a lifetime. The parameters go after the path,
//! as in a URL, and the path is then written to instead of read:
//!
//! ```text
//! bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate
//! ```
//!
//! A `kh://` reference points at a temporary value the user handed over in
//! the chat (`/kh`), kept in the session's own corner of the vault:
//!
//! ```text
//! kh://k7f3a9qd
//!      └─ id ─┘
//! ```
//!
//! An `ext://` reference points at an entry of a provider the operator
//! defined: a password manager or another store with a command-line tool
//! ([`crate::provider`]). The optional part after `#` picks a line or a
//! field of what the provider prints:
//!
//! ```text
//! ext://pass/work/github#1
//!       └─── path ─────┘ └ key
//! ```
//!
//! `path` is relative to the KV mount for `vault://` and to the OpenBao root
//! for `bao://`; `key` is the field in the response.

use std::fmt;
use std::sync::LazyLock;

use regex::Regex;

use crate::error::{Error, Kind, Result};

/// Stored secret in the KV mount.
pub const SCHEME: &str = "vault://";
/// Dynamic secret, read at execution time.
pub const DYNAMIC_SCHEME: &str = "bao://";
/// Temporary value of this session.
pub const TEMP_SCHEME: &str = "kh://";
/// Entry of a provider outside the vault.
pub const EXTERNAL_SCHEME: &str = "ext://";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    Stored,
    Dynamic,
    Temporary,
    External,
}

/// Identifies one field of a secret.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ref {
    /// Secret path, for example `my-project/dev` or `aws/creds/deploy`; the
    /// id for a temporary value.
    pub path: String,
    /// Field, for example `API_TOKEN` or `access_key`; empty for a temporary
    /// value.
    pub key: String,
    pub kind: RefKind,
    /// Parameters of a dynamic secret, in the order written. Empty for
    /// every other reference.
    pub params: Vec<(String, String)>,
}

impl Ref {
    pub fn stored(path: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            key: key.into(),
            kind: RefKind::Stored,
            params: Vec::new(),
        }
    }

    pub fn dynamic(path: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            key: key.into(),
            kind: RefKind::Dynamic,
            params: Vec::new(),
        }
    }

    pub fn temporary(id: impl Into<String>) -> Self {
        Self {
            path: id.into(),
            key: String::new(),
            kind: RefKind::Temporary,
            params: Vec::new(),
        }
    }

    /// An entry of a provider: `path` is the provider's name and the entry,
    /// `key` what to pick from the output (empty for all of it).
    pub fn external(path: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            key: key.into(),
            kind: RefKind::External,
            params: Vec::new(),
        }
    }

    /// What a dynamic reference asks the vault for: the path, and the
    /// parameters as written after it. Two fields of the same source come
    /// from the same answer.
    pub fn source(&self) -> String {
        if self.params.is_empty() {
            return self.path.clone();
        }
        let query: Vec<String> = self
            .params
            .iter()
            .map(|(name, value)| format!("{name}={}", encode_param(value)))
            .collect();
        format!("{}?{}", self.path, query.join("&"))
    }

    pub fn is_dynamic(&self) -> bool {
        self.kind == RefKind::Dynamic
    }

    pub fn is_temporary(&self) -> bool {
        self.kind == RefKind::Temporary
    }

    /// Whether a `vault://` reference is inside the scope (a path prefix). An
    /// empty scope accepts everything. Dynamic references are checked against
    /// their own allow list, and temporary ones belong to the session.
    pub fn in_scope(&self, scope: &str) -> bool {
        let scope = scope.trim_matches('/');
        if scope.is_empty() || self.path == scope {
            return true;
        }
        self.path
            .strip_prefix(scope)
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

/// The canonical form: `vault://path/key`, `bao://path#key` or `kh://id`.
impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            RefKind::Stored => write!(f, "{SCHEME}{}/{}", self.path, self.key),
            RefKind::Dynamic => write!(f, "{DYNAMIC_SCHEME}{}#{}", self.source(), self.key),
            RefKind::Temporary => write!(f, "{TEMP_SCHEME}{}", self.path),
            RefKind::External if self.key.is_empty() => write!(f, "{EXTERNAL_SCHEME}{}", self.path),
            RefKind::External => write!(f, "{EXTERNAL_SCHEME}{}#{}", self.path, self.key),
        }
    }
}

// "@" is allowed because OpenBao role names may contain it.
static SEGMENT_RE: LazyLock<Regex> = LazyLock::new(|| crate::pattern(r"^[A-Za-z0-9_.@-]+$"));

fn valid_segment(s: &str) -> bool {
    s != "." && s != ".." && SEGMENT_RE.is_match(s)
}

fn invalid(msg: String) -> Error {
    Error::new(Kind::Invalid, format!("invalid reference: {msg}"))
}

/// Parses `vault://a/b/KEY`, `bao://a/b#field` or `kh://id`. It requires a
/// path and a key, and rejects empty segments, "." and "..".
pub fn parse(s: &str) -> Result<Ref> {
    if let Some(rest) = s.strip_prefix(DYNAMIC_SCHEME) {
        let Some((source, key)) = rest.split_once('#') else {
            return Err(invalid(format!("{s:?} needs #field after the path")));
        };
        let (path, query) = source.split_once('?').unwrap_or((source, ""));
        if valid_path(path).is_err() || valid_key(key).is_err() {
            return Err(invalid(format!("{s:?}")));
        }
        let mut r = Ref::dynamic(path, key);
        if source.contains('?') {
            r.params = parse_params(query).ok_or_else(|| {
                invalid(format!(
                    "{s:?}: parameters are name=value pairs joined by &"
                ))
            })?;
        }
        return Ok(r);
    }
    if let Some(rest) = s.strip_prefix(EXTERNAL_SCHEME) {
        let (path, key) = rest.split_once('#').unwrap_or((rest, ""));
        // A provider's name and at least one segment for the entry.
        let complete = path.contains('/') && valid_path(path).is_ok();
        if !complete || (rest.contains('#') && valid_key(key).is_err()) {
            return Err(invalid(format!(
                "{s:?} needs a provider and an entry: ext://provider/entry"
            )));
        }
        return Ok(Ref::external(path, key));
    }
    if let Some(id) = s.strip_prefix(TEMP_SCHEME) {
        if !valid_segment(id) {
            return Err(invalid(format!("{s:?}")));
        }
        return Ok(Ref::temporary(id));
    }
    let Some(rest) = s.strip_prefix(SCHEME) else {
        return Err(invalid(format!("{s:?} does not start with {SCHEME}")));
    };
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 2 {
        return Err(invalid(format!("{s:?} needs a path and a key")));
    }
    if let Some(bad) = parts.iter().find(|p| !valid_segment(p)) {
        return Err(invalid(format!("segment {bad:?} in {s:?}")));
    }
    match parts.split_last() {
        Some((key, path)) => Ok(Ref::stored(path.join("/"), *key)),
        None => Err(invalid(format!("{s:?} needs a path and a key"))),
    }
}

/// The characters a parameter value may have as they are; any other is
/// written as `%XX`.
fn plain_in_param(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | ':' | '/' | ',' | '*' | '+' | '-')
}

fn encode_param(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if plain_in_param(char::from(byte)) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `name=value&name=value`, with `%XX` in a value for any character that
/// cannot be written as it is. `None` when it is not that.
fn parse_params(query: &str) -> Option<Vec<(String, String)>> {
    let mut params = Vec::new();
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=')?;
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        let mut bytes = Vec::with_capacity(value.len());
        let mut rest = value;
        while let Some(c) = rest.chars().next() {
            if c == '%' {
                let hex = rest.get(1..3)?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                rest = &rest[3..];
            } else if plain_in_param(c) {
                bytes.push(c as u8);
                rest = &rest[1..];
            } else {
                return None;
            }
        }
        params.push((name.to_owned(), String::from_utf8(bytes).ok()?));
    }
    Some(params)
}

/// Checks a secret path (`my-project/dev`) with the same segment rules as a
/// reference, so anything stored can later be referenced.
pub fn valid_path(path: &str) -> Result<()> {
    if path.is_empty() {
        return Err(invalid("empty path".into()));
    }
    match path.split('/').find(|p| !valid_segment(p)) {
        Some(bad) => Err(invalid(format!("segment {bad:?} in {path:?}"))),
        None => Ok(()),
    }
}

/// Checks a field name with the same rule as a path segment.
pub fn valid_key(key: &str) -> Result<()> {
    if valid_segment(key) {
        Ok(())
    } else {
        Err(invalid(format!("key {key:?}")))
    }
}

static PLACEHOLDER_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern(r"\{\{\s*((?:vault|bao|kh|ext)://[^{}\s]+)\s*\}\}"));

/// Whether the text contains any `{{vault://...}}`, `{{bao://...}}`,
/// `{{kh://...}}` or `{{ext://...}}`.
pub fn has_placeholder(s: &str) -> bool {
    PLACEHOLDER_RE.is_match(s)
}

/// Whether the text has a placeholder that only a session with the vault
/// can resolve: any of them except `{{ext://...}}`.
pub fn needs_vault(s: &str) -> bool {
    PLACEHOLDER_RE
        .captures_iter(s)
        .any(|caps| !caps[1].starts_with(EXTERNAL_SCHEME))
}

/// Returns the value of a reference. Errors must not contain the value.
pub trait Resolver: Send {
    fn resolve(&mut self, r: &Ref) -> impl Future<Output = Result<String>> + Send;
}

/// A plain function is a resolver: enough for values already at hand.
impl<F> Resolver for F
where
    F: FnMut(&Ref) -> Result<String> + Send,
{
    async fn resolve(&mut self, r: &Ref) -> Result<String> {
        self(r)
    }
}

/// Replaces each placeholder with its resolved value. Returns the expanded
/// text and the references used, in order of appearance. It stops at the
/// first reference that is malformed or cannot be resolved; the resolver's
/// error comes back prefixed with the reference, never with a value.
pub async fn expand(s: &str, resolver: &mut impl Resolver) -> Result<(String, Vec<Ref>)> {
    let mut out = String::with_capacity(s.len());
    let mut used = Vec::new();
    let mut last = 0;
    for caps in PLACEHOLDER_RE.captures_iter(s) {
        let Some(whole) = caps.get(0) else { continue };
        let r = parse(&caps[1])?;
        let value = resolver.resolve(&r).await.map_err(|e| e.context(&r))?;
        out.push_str(&s[last..whole.start()]);
        out.push_str(&value);
        last = whole.end();
        used.push(r);
    }
    out.push_str(&s[last..]);
    Ok((out, used))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn block_on<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn parse_stored() {
        let r = parse("vault://my-project/dev/API_TOKEN").unwrap();
        assert_eq!(
            (r.path.as_str(), r.key.as_str()),
            ("my-project/dev", "API_TOKEN")
        );
        assert_eq!(r.to_string(), "vault://my-project/dev/API_TOKEN");
    }

    #[test]
    fn parse_dynamic_with_parameters() {
        let text = "bao://pki/issue/agent?common_name=svc.example.test&ttl=10m#certificate";
        let r = parse(text).unwrap();
        assert_eq!(
            (r.path.as_str(), r.key.as_str()),
            ("pki/issue/agent", "certificate")
        );
        assert_eq!(
            r.params,
            [
                ("common_name".to_owned(), "svc.example.test".to_owned()),
                ("ttl".to_owned(), "10m".to_owned())
            ]
        );
        assert_eq!(r.to_string(), text);
        assert_eq!(
            r.source(),
            "pki/issue/agent?common_name=svc.example.test&ttl=10m"
        );
        // A value with a space or an equals sign is written with %XX.
        let r =
            parse("bao://ssh/sign/deploy?public_key=ssh-ed25519%20AAAA%3D%3D#signed_key").unwrap();
        assert_eq!(r.params[0].1, "ssh-ed25519 AAAA==");
        assert_eq!(
            r.to_string(),
            "bao://ssh/sign/deploy?public_key=ssh-ed25519%20AAAA%3D%3D#signed_key"
        );
        // Without parameters nothing changes.
        assert!(
            parse("bao://aws/creds/deploy#access_key")
                .unwrap()
                .params
                .is_empty()
        );
        for bad in [
            "bao://pki/issue/agent?#certificate",
            "bao://pki/issue/agent?common_name#certificate",
            "bao://pki/issue/agent?=x#certificate",
            "bao://pki/issue/agent?a=b c#certificate",
            "bao://pki/issue/agent?a=%zz#certificate",
            "bao://pki/issue/agent?a-b=c#certificate",
        ] {
            assert!(parse(bad).expect_err(bad).is(Kind::Invalid), "{bad}");
        }
    }

    #[test]
    fn parse_external() {
        let r = parse("ext://pass/work/github").unwrap();
        assert_eq!(
            (r.path.as_str(), r.key.as_str(), r.kind),
            ("pass/work/github", "", RefKind::External)
        );
        assert_eq!(r.to_string(), "ext://pass/work/github");
        let r = parse("ext://bw/db#password").unwrap();
        assert_eq!((r.path.as_str(), r.key.as_str()), ("bw/db", "password"));
        assert_eq!(r.to_string(), "ext://bw/db#password");
        assert_eq!(parse("ext://pass/x#1").unwrap().key, "1");
        for s in [
            "ext://pass",
            "ext://",
            "ext://pass/",
            "ext://pass/a b",
            "ext://pass/x#",
            "ext://pass/../x",
        ] {
            assert!(parse(s).expect_err(s).is(Kind::Invalid), "{s}");
        }
    }

    #[test]
    fn only_ext_placeholders_do_without_the_vault() {
        assert!(!needs_vault("-H {{ext://pass/x}} plain"));
        assert!(!needs_vault("no placeholder"));
        assert!(needs_vault("{{ext://pass/x}} {{vault://p/K}}"));
        assert!(needs_vault("{{kh://abc23456}}"));
        assert!(has_placeholder("{{ext://pass/x#1}}"));
    }

    #[test]
    fn parse_rejects_malformed() {
        for s in [
            "my-project/dev/X", // no scheme
            "vault://X",        // no path
            "vault://a//X",     // empty segment
            "vault://a/../X",   // traversal
            "vault://a/b c/X",  // space
            "vault://a/b/",     // empty key
        ] {
            let err = parse(s).expect_err(s);
            assert!(err.is(Kind::Invalid), "parse({s:?}) = {err}");
        }
    }

    #[test]
    fn in_scope() {
        let r = Ref::stored("client-a/prod", "K");
        for (scope, want) in [
            ("", true),
            ("client-a", true),
            ("client-a/prod", true),
            ("/client-a/", true),
            ("client", false),
            ("client-b", false),
        ] {
            assert_eq!(r.in_scope(scope), want, "in_scope({scope:?})");
        }
    }

    #[test]
    fn expand_replaces_in_order() {
        let vals = HashMap::from([
            ("vault://p/dev/TOKEN", "s3cr3t"),
            ("vault://p/dev/USER", "alice"),
        ]);
        let mut resolve = |r: &Ref| {
            vals.get(r.to_string().as_str())
                .map(|v| v.to_string())
                .ok_or_else(|| Error::new(Kind::NotFound, "not found"))
        };
        let (out, used) = block_on(expand(
            "Bearer {{vault://p/dev/TOKEN}} user={{ vault://p/dev/USER }}",
            &mut resolve,
        ))
        .unwrap();
        assert_eq!(out, "Bearer s3cr3t user=alice");
        assert_eq!(
            used.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
            ["TOKEN", "USER"]
        );

        let err = block_on(expand("{{vault://p/dev/MISSING}}", &mut resolve)).unwrap_err();
        assert_eq!(err.to_string(), "vault://p/dev/MISSING: not found");

        let (out, used) = block_on(expand("no placeholder", &mut resolve)).unwrap();
        assert_eq!(out, "no placeholder");
        assert!(used.is_empty());
    }

    #[test]
    fn parse_dynamic() {
        let r = parse("bao://aws/creds/deploy#access_key").unwrap();
        assert!(r.is_dynamic());
        assert_eq!(
            (r.path.as_str(), r.key.as_str()),
            ("aws/creds/deploy", "access_key")
        );
        assert_eq!(r.to_string(), "bao://aws/creds/deploy#access_key");
        for bad in [
            "bao://aws/creds/deploy",
            "bao://#k",
            "bao://a/../b#k",
            "bao://a/b#",
            "bao://a b#k",
        ] {
            assert!(parse(bad).is_err(), "parse({bad:?})");
        }
    }

    #[test]
    fn parse_temporary() {
        let r = parse("kh://k7f3a9qd").unwrap();
        assert!(r.is_temporary());
        assert_eq!(r.to_string(), "kh://k7f3a9qd");
        for bad in ["kh://", "kh://a/b", "kh://..", "kh://a b"] {
            assert!(parse(bad).is_err(), "parse({bad:?})");
        }
    }

    #[test]
    fn expand_mixes_kinds() {
        let (got, used) = block_on(expand(
            "k={{bao://aws/creds/deploy#access_key}} v={{vault://p/K}} t={{kh://abc}}",
            &mut |r: &Ref| {
                Ok(format!(
                    "<{}>",
                    if r.is_temporary() { &r.path } else { &r.key }
                ))
            },
        ))
        .unwrap();
        assert_eq!(got, "k=<access_key> v=<K> t=<abc>");
        assert_eq!(
            used.iter().map(|r| r.kind).collect::<Vec<_>>(),
            [RefKind::Dynamic, RefKind::Stored, RefKind::Temporary]
        );
    }

    #[test]
    fn valid_path_and_key() {
        for p in [
            "my-project",
            "my-project/dev",
            "a.b/c_d",
            "aws/creds/role@x",
        ] {
            assert!(valid_path(p).is_ok(), "valid_path({p:?})");
        }
        for p in ["", "a//b", "../x", "a/./b", "a b", "a/{{x}}"] {
            assert!(valid_path(p).is_err(), "valid_path({p:?})");
        }
        for k in ["", "a/b", "..", "A B"] {
            assert!(valid_key(k).is_err(), "valid_key({k:?})");
        }
    }
}
