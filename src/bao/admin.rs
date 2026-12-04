//! What the person at the vault does from the console: keep values in the
//! project, give the agent a session, and sign out. These calls run with the
//! person's own token, never with an agent's, and only the console makes
//! them. Values go in; none comes back out.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{CallError, Store, clean_err};
use crate::error::{Error, Kind, Result};
use crate::refs;

/// A path the console writes: inside the project, and a valid name.
fn checked(store: &Store, path: &str) -> Result<String> {
    let path = path.trim().trim_matches('/');
    refs::valid_path(path)?;
    let inside = store.scope.is_empty()
        || path == store.scope
        || path.starts_with(&format!("{}/", store.scope));
    if !inside {
        return Err(Error::new(
            Kind::Invalid,
            format!("{path} is outside the project {}", store.scope),
        ));
    }
    Ok(path.to_owned())
}

impl Store {
    /// The project this session was opened for.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// The address of the vault this session talks to.
    pub fn addr(&self) -> &str {
        &self.c.addr
    }

    /// The KV mount of the project.
    pub fn mount(&self) -> &str {
        &self.mount
    }

    /// Sets one field of a secret, keeping its other fields. Check-and-set
    /// on the version read, so a change made meanwhile is not overwritten.
    pub async fn put_value(&self, path: &str, key: &str, value: &str) -> Result<()> {
        let path = checked(self, path)?;
        refs::valid_key(key)?;
        if value.is_empty() {
            return Err(Error::new(Kind::Invalid, "the value is empty"));
        }
        let (mut data, version) = self.kv_get(&path).await?.unwrap_or((Map::new(), 0));
        data.insert(key.to_owned(), Value::String(value.to_owned()));
        self.kv_write(&path, data, version).await
    }

    /// Removes one field of a secret; the secret itself when it was the
    /// last one.
    pub async fn remove_value(&self, path: &str, key: &str) -> Result<()> {
        let path = checked(self, path)?;
        let Some((mut data, version)) = self.kv_get(&path).await? else {
            return Err(Error::new(Kind::NotFound, "reference not found"));
        };
        if data.remove(key).is_none() {
            return Err(Error::new(Kind::NotFound, "reference not found"));
        }
        if data.is_empty() {
            return self
                .c
                .call(
                    Method::DELETE,
                    &format!("{}/metadata/{path}", self.mount),
                    None,
                )
                .await
                .map(drop)
                .map_err(|e| clean_err(&format!("delete {path}"), e));
        }
        self.kv_write(&path, data, version).await
    }

    async fn kv_write(&self, path: &str, data: Map<String, Value>, version: u64) -> Result<()> {
        let body = json!({ "data": data, "options": { "cas": version } });
        match self
            .c
            .call(
                Method::POST,
                &format!("{}/data/{path}", self.mount),
                Some(&body),
            )
            .await
        {
            Ok(_) => Ok(()),
            // KV v2 answers 400 when the version changed since it was read.
            Err(CallError::Status(400)) => Err(Error::other(format!(
                "write {path}: the secret changed meanwhile, or the mount is not KV version 2; try again"
            ))),
            Err(e) => Err(clean_err(&format!("write {path}"), e)),
        }
    }

    /// The read policy of the project, as `deploy/policy-project-read.hcl`
    /// has it, for this mount and scope.
    pub fn read_policy(&self) -> String {
        let (mount, scope) = (&self.mount, &self.scope);
        format!(
            "# Written by the Keyholder console: read and list {mount}/{scope}.\n\
             path \"{mount}/data/{scope}/*\" {{\n  capabilities = [\"read\"]\n}}\n\
             path \"{mount}/metadata/{scope}\" {{\n  capabilities = [\"list\"]\n}}\n\
             path \"{mount}/metadata/{scope}/*\" {{\n  capabilities = [\"list\", \"read\"]\n}}\n"
        )
    }

    /// Writes a policy under a name.
    pub async fn write_policy(&self, name: &str, text: &str) -> Result<()> {
        refs::valid_key(name)?;
        self.c
            .call(
                Method::PUT,
                &format!("sys/policies/acl/{name}"),
                Some(&json!({ "policy": text })),
            )
            .await
            .map(drop)
            .map_err(|e| clean_err(&format!("write policy {name}"), e))
    }

    /// Creates a token for the agent with these policies, lasting `ttl` at
    /// most, and returns it wrapped: usable once, within `wrap_ttl`. The
    /// token is an orphan: it does not die when the console's own token is
    /// revoked at sign-out or runs out.
    pub async fn issue_session(
        &self,
        policies: &[String],
        ttl: Duration,
        wrap_ttl: Duration,
    ) -> Result<String> {
        let ttl = format!("{}s", ttl.as_secs());
        let body = json!({
            "policies": policies,
            "ttl": ttl,
            "explicit_max_ttl": ttl,
            "display_name": "keyholder-agent",
        });
        let (status, sec) = self
            .c
            .send_wrapped(
                "auth/token/create-orphan",
                &body,
                &format!("{}s", wrap_ttl.as_secs()),
            )
            .await
            .map_err(|e| clean_err("create the session token", e))?;
        if status >= 400 {
            return Err(clean_err(
                "create the session token",
                CallError::Status(status),
            ));
        }
        sec["wrap_info"]["token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| Error::other("the vault did not wrap the session token"))
    }

    /// Revokes this session's own token: signing out.
    pub async fn revoke_self(&self) {
        let _ = self
            .c
            .call(Method::POST, "auth/token/revoke-self", None)
            .await;
    }

    /// The display name and policies of this session's token.
    pub async fn whoami(&self) -> Result<(String, Vec<String>)> {
        let sec = self
            .c
            .call(Method::GET, "auth/token/lookup-self", None)
            .await
            .map_err(|e| clean_err("look up token", e))?;
        let data = &sec["data"];
        let name = data["display_name"].as_str().unwrap_or_default().to_owned();
        let mut policies: Vec<String> = ["policies", "identity_policies"]
            .iter()
            .flat_map(|field| data[*field].as_array().cloned().unwrap_or_default())
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        policies.dedup();
        Ok((name, policies))
    }
}
