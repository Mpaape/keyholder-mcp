//! Secrets that live outside the vault: in a password manager or another
//! secret store that has a command-line tool.
//!
//! The operator names a provider and gives the command that prints one
//! secret, with `{key}` where the entry's name goes:
//!
//! ```text
//! KEYHOLDER_PROVIDER_PASS='["pass","show","{key}"]'
//! KEYHOLDER_PROVIDER_OP='["op","read","op://{key}"]'
//! ```
//!
//! The agent then writes `{{ext://pass/work/github}}`. Keyholder runs the
//! command, without a shell, when the reference is used, and takes what it
//! prints as the value. The agent chooses the entry, never the command.
//!
//! A reference may end with `#<field>`: a number picks that line of the
//! output (`#1`, the password line of a `pass` entry), a name picks that
//! field when the output is a JSON object (`#password`).

use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use crate::error::{Error, Kind, Result};
use crate::refs::Ref;

/// The variables that define providers start with this.
pub const ENV_PREFIX: &str = "KEYHOLDER_PROVIDER_";

/// Where the entry's name goes in a provider's command.
const KEY: &str = "{key}";

/// How long a provider's command may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The most a provider's command may print: more than any secret needs.
const MAX_OUTPUT: usize = 64 * 1024;

/// The providers the operator defined, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Providers {
    commands: BTreeMap<String, Vec<String>>,
}

impl Providers {
    /// Reads every `KEYHOLDER_PROVIDER_<NAME>` among the given variables.
    /// The value is the command as a JSON list of strings; the name is used
    /// in lower case.
    pub fn from_vars(vars: impl IntoIterator<Item = (String, String)>) -> Result<Self> {
        let mut commands = BTreeMap::new();
        for (name, value) in vars {
            let Some(suffix) = name.strip_prefix(ENV_PREFIX).filter(|s| !s.is_empty()) else {
                continue;
            };
            let invalid = |why: &str| Error::other(format!("invalid {name}: {why}"));
            let provider = suffix.to_ascii_lowercase();
            if crate::refs::valid_key(&provider).is_err() {
                return Err(invalid("the name may have letters, digits, _ . @ and -"));
            }
            let command: Vec<String> = serde_json::from_str(&value).map_err(|_| {
                invalid(
                    "it must be a JSON list of strings, for example [\"pass\",\"show\",\"{key}\"]",
                )
            })?;
            if command.first().is_none_or(String::is_empty) {
                return Err(invalid("the list needs a command"));
            }
            if !command.iter().skip(1).any(|arg| arg.contains(KEY)) {
                return Err(invalid("one argument must contain {key}, the entry's name"));
            }
            commands.insert(provider, command);
        }
        Ok(Self { commands })
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// The names of the providers, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.commands.keys().map(String::as_str)
    }

    /// Runs the provider's command for the entry and returns the value. An
    /// error never carries what the command printed.
    pub async fn resolve(&self, r: &Ref) -> Result<String> {
        let (provider, key) = r.path.split_once('/').ok_or_else(|| {
            Error::new(
                Kind::Invalid,
                "an ext:// reference needs a provider and an entry",
            )
        })?;
        let command = self.commands.get(provider).ok_or_else(|| {
            let known: Vec<&str> = self.names().collect();
            Error::new(
                Kind::NotFound,
                format!(
                    "no provider named {provider:?} (defined: {})",
                    if known.is_empty() {
                        "none".to_owned()
                    } else {
                        known.join(", ")
                    }
                ),
            )
        })?;
        let Some((program, args)) = command.split_first() else {
            return Err(Error::other(format!("provider {provider} has no command")));
        };
        let child = tokio::process::Command::new(program)
            .args(args.iter().map(|arg| arg.replace(KEY, key)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::other(format!("provider {provider}: start {program:?}: {e}")))?;
        let done = tokio::time::timeout(TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| {
                Error::other(format!(
                    "provider {provider}: no answer in {}s",
                    TIMEOUT.as_secs()
                ))
            })?
            .map_err(|e| Error::other(format!("provider {provider}: {e}")))?;
        if !done.status.success() {
            return Err(Error::new(
                Kind::NotFound,
                format!(
                    "provider {provider} did not return the entry (exit code {})",
                    done.status.code().unwrap_or(-1)
                ),
            ));
        }
        if done.stdout.len() > MAX_OUTPUT {
            return Err(Error::other(format!(
                "provider {provider}: the output is too large to be a secret"
            )));
        }
        let output = String::from_utf8(done.stdout)
            .map_err(|_| Error::other(format!("provider {provider}: the output is not text")))?;
        select(&output, &r.key)
    }
}

/// The part of a provider's output a reference asks for: all of it, one
/// line, or one field of a JSON object.
fn select(output: &str, field: &str) -> Result<String> {
    let whole = output.strip_suffix('\n').unwrap_or(output);
    let whole = whole.strip_suffix('\r').unwrap_or(whole);
    let value = if field.is_empty() {
        whole.to_owned()
    } else if let Ok(line) = field.parse::<usize>() {
        line.checked_sub(1)
            .and_then(|index| whole.lines().nth(index))
            .ok_or_else(|| Error::new(Kind::NotFound, format!("the entry has no line {field}")))?
            .to_owned()
    } else {
        let object: serde_json::Value = serde_json::from_str(whole).map_err(|_| {
            Error::other(format!(
                "#{field} needs the provider to print a JSON object"
            ))
        })?;
        match &object[field] {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Number(number) => number.to_string(),
            serde_json::Value::Null => {
                return Err(Error::new(
                    Kind::NotFound,
                    format!("the entry has no field {field}"),
                ));
            }
            _ => return Err(Error::other(format!("field {field} is not text"))),
        }
    };
    if value.is_empty() {
        return Err(Error::new(
            Kind::NotFound,
            "the provider returned an empty value",
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn reads_providers_and_ignores_other_variables() {
        let p = Providers::from_vars(vars(&[
            ("KEYHOLDER_PROVIDER_PASS", r#"["pass","show","{key}"]"#),
            ("KEYHOLDER_PROVIDER_OP", r#"["op","read","op://{key}"]"#),
            ("KEYHOLDER_SCOPE", "my-project"),
            ("PATH", "/usr/bin"),
        ]))
        .unwrap();
        assert_eq!(p.names().collect::<Vec<_>>(), ["op", "pass"]);
        assert!(
            Providers::from_vars(vars(&[("HOME", "/x")]))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn refuses_a_definition_that_cannot_work() {
        for (value, why) in [
            ("pass show {key}", "JSON list"),
            (r#"["pass","show"]"#, "{key}"),
            (r#"["{key}"]"#, "{key}"),
            ("[]", "needs a command"),
            (r#"[""]"#, "needs a command"),
        ] {
            let err = Providers::from_vars(vars(&[("KEYHOLDER_PROVIDER_X", value)]))
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("KEYHOLDER_PROVIDER_X") && err.contains(why),
                "{value}: {err}"
            );
        }
        assert!(
            Providers::from_vars(vars(&[("KEYHOLDER_PROVIDER_A/B", r#"["x","{key}"]"#)])).is_err()
        );
    }

    #[test]
    fn selects_the_whole_output_a_line_or_a_json_field() {
        assert_eq!(select("pw-fake\n", "").unwrap(), "pw-fake");
        assert_eq!(select("pw-fake\r\n", "").unwrap(), "pw-fake");
        assert_eq!(
            select("pw-fake\nuser: ana\n", "").unwrap(),
            "pw-fake\nuser: ana"
        );
        assert_eq!(select("pw-fake\nuser: ana\n", "1").unwrap(), "pw-fake");
        assert_eq!(select("pw-fake\nuser: ana\n", "2").unwrap(), "user: ana");
        assert!(select("pw-fake\n", "3").unwrap_err().is(Kind::NotFound));
        assert!(select("pw-fake\n", "0").unwrap_err().is(Kind::NotFound));
        let json = r#"{"username":"ana","password":"pw-fake","port":5432,"tags":["a"]}"#;
        assert_eq!(select(json, "password").unwrap(), "pw-fake");
        assert_eq!(select(json, "port").unwrap(), "5432");
        assert!(select(json, "missing").unwrap_err().is(Kind::NotFound));
        assert!(select(json, "tags").is_err());
        assert!(select("not json", "password").is_err());
        assert!(select("\n", "").unwrap_err().is(Kind::NotFound));
    }

    /// The test child program as a provider: a real process, as a password
    /// manager's command would be.
    fn helper() -> Providers {
        let program = crate::testutil::helper_dir()
            .join(format!("kh-helper{}", std::env::consts::EXE_SUFFIX));
        let command =
            serde_json::json!([program.to_string_lossy(), "provider", "{key}"]).to_string();
        Providers::from_vars(vars(&[("KEYHOLDER_PROVIDER_TOOL", command.as_str())])).unwrap()
    }

    #[tokio::test]
    async fn runs_the_command_and_takes_what_it_prints() {
        let p = helper();
        let get = |path: &'static str, field: &'static str| {
            let p = &p;
            async move { p.resolve(&Ref::external(path, field)).await }
        };
        assert_eq!(
            get("tool/work/github", "").await.unwrap(),
            "pw-fake-from-a-provider\nuser: ana"
        );
        assert_eq!(
            get("tool/work/github", "1").await.unwrap(),
            "pw-fake-from-a-provider"
        );
        assert_eq!(
            get("tool/db", "password").await.unwrap(),
            "pw-fake-json-field"
        );
        assert_eq!(get("tool/db", "port").await.unwrap(), "5432");
    }

    #[tokio::test]
    async fn a_failed_command_says_so_without_what_it_printed() {
        let p = helper();
        let err = p
            .resolve(&Ref::external("tool/no-such-entry", ""))
            .await
            .unwrap_err();
        assert!(err.is(Kind::NotFound));
        assert_eq!(
            err.to_string(),
            "provider tool did not return the entry (exit code 1)"
        );
        let err = p
            .resolve(&Ref::external("tool/noisy", ""))
            .await
            .unwrap_err()
            .to_string();
        assert!(!err.contains("pw-fake"), "{err}");
    }

    #[tokio::test]
    async fn an_unknown_provider_is_named_with_the_known_ones() {
        let p = Providers::from_vars(vars(&[(
            "KEYHOLDER_PROVIDER_PASS",
            r#"["pass","show","{key}"]"#,
        )]))
        .unwrap();
        let err = p
            .resolve(&Ref::external("op/x", ""))
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(err, "no provider named \"op\" (defined: pass)");
    }
}
