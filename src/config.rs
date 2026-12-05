//! Keyholder's own configuration, from environment variables:
//!
//! ```text
//! KEYHOLDER_KV_MOUNT   KV v2 mount (default: secret)
//! KEYHOLDER_SCOPE      project path prefix, for example my-project
//! KEYHOLDER_ALLOW      allowed commands, comma separated, for example curl,aws
//! KEYHOLDER_DYNAMIC    OpenBao paths of dynamic secrets the agent may use, comma
//!                      separated, for example aws/creds/deploy,gcp/roleset/viewer/token
//! KEYHOLDER_TIMEOUT    maximum time per run (default: 5m)
//! KEYHOLDER_TEMP_TTL   how long a value given with /kh is kept (default: 1h)
//! KEYHOLDER_PROVIDER_<NAME>   a command that prints one secret of a store
//!                      outside the vault, as a JSON list with {key}, for
//!                      example ["pass","show","{key}"]
//! ```
//!
//! The vault's address, token and TLS settings are read by [`crate::bao::Config`].

use std::collections::BTreeSet;
use std::time::Duration;

use crate::clock;
use crate::error::{Error, Result};
use crate::provider::Providers;
use crate::refs;
use crate::runner;

pub const DEFAULT_TEMP_TTL: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone)]
pub struct Config {
    pub mount: String,
    pub scope: String,
    pub allow: BTreeSet<String>,
    pub dynamic: Vec<String>,
    pub timeout: Duration,
    pub temp_ttl: Duration,
    /// Stores outside the vault, reached through `ext://` references.
    pub providers: Providers,
    /// The vault is the personal one `keyholder-mcp setup` made: the agent
    /// tells the user to keep a new value with `keyholder-mcp set`.
    pub personal: bool,
    /// Why the personal vault could not be reached at startup.
    pub personal_error: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let mut cfg = Self::from_lookup(|name| std::env::var(name).ok())?;
        cfg.providers = Providers::from_vars(std::env::vars())?;
        Ok(cfg)
    }

    /// Builds the configuration from any source of variables.
    pub fn from_lookup(var: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let get = |name: &str| var(name).unwrap_or_default();
        let list = |name: &str| {
            get(name)
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        let duration = |name: &str, default: Duration| match get(name) {
            v if v.is_empty() => Ok(default),
            v => clock::parse_duration(&v)
                .ok_or_else(|| Error::other(format!("invalid {name}: {v:?}"))),
        };

        let mut dynamic = Vec::new();
        for entry in list("KEYHOLDER_DYNAMIC") {
            let path = entry.trim_matches('/');
            if path.is_empty() {
                continue;
            }
            refs::valid_path(path).map_err(|e| e.context("invalid KEYHOLDER_DYNAMIC entry"))?;
            dynamic.push(path.to_owned());
        }
        let mount = get("KEYHOLDER_KV_MOUNT");
        Ok(Self {
            mount: if mount.is_empty() {
                "secret".into()
            } else {
                mount
            },
            scope: get("KEYHOLDER_SCOPE").trim_matches('/').to_owned(),
            allow: list("KEYHOLDER_ALLOW").into_iter().collect(),
            dynamic,
            timeout: duration("KEYHOLDER_TIMEOUT", runner::DEFAULT_TIMEOUT)?,
            temp_ttl: duration("KEYHOLDER_TEMP_TTL", DEFAULT_TEMP_TTL)?,
            providers: Providers::default(),
            personal: false,
            personal_error: String::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn load(vars: &[(&str, &str)]) -> Result<Config> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|name| map.get(name).cloned())
    }

    #[test]
    fn defaults() {
        let c = load(&[]).unwrap();
        assert_eq!((c.mount.as_str(), c.scope.as_str()), ("secret", ""));
        assert!(c.allow.is_empty() && c.dynamic.is_empty());
        assert_eq!(
            (c.timeout, c.temp_ttl),
            (runner::DEFAULT_TIMEOUT, DEFAULT_TEMP_TTL)
        );
    }

    #[test]
    fn reads_and_trims() {
        let c = load(&[
            ("KEYHOLDER_SCOPE", "/my-project/"),
            ("KEYHOLDER_ALLOW", "curl, aws ,,"),
            (
                "KEYHOLDER_DYNAMIC",
                "/aws/creds/deploy/, gcp/roleset/viewer/token",
            ),
            ("KEYHOLDER_TIMEOUT", "90s"),
            ("KEYHOLDER_TEMP_TTL", "10m"),
        ])
        .unwrap();
        assert_eq!(c.scope, "my-project");
        assert_eq!(c.allow.iter().collect::<Vec<_>>(), ["aws", "curl"]);
        assert_eq!(c.dynamic, ["aws/creds/deploy", "gcp/roleset/viewer/token"]);
        assert_eq!(
            (c.timeout, c.temp_ttl),
            (Duration::from_secs(90), Duration::from_secs(600))
        );
    }

    #[test]
    fn refuses_bad_values() {
        assert!(
            load(&[("KEYHOLDER_TIMEOUT", "soon")])
                .unwrap_err()
                .to_string()
                .contains("invalid KEYHOLDER_TIMEOUT")
        );
        assert!(load(&[("KEYHOLDER_TEMP_TTL", "0s")]).is_err());
        assert!(
            load(&[("KEYHOLDER_DYNAMIC", "aws/../x")])
                .unwrap_err()
                .to_string()
                .contains("invalid KEYHOLDER_DYNAMIC entry")
        );
    }
}
