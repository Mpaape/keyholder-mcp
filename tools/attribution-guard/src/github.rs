//! The GitHub side: run by `.github/workflows/attribution.yml`.
//!
//! - `issues`, `issue_comment`, `pull_request_target`: removes attribution
//!   lines and footers from the body that triggered the event, then saves it
//!   back.
//! - `pull_request_target`: fails when a commit message in the pull request
//!   has an AI trailer or footer.
//! - `workflow_dispatch`: cleans every issue, pull request and comment body.
//!
//! Bodies are data only: they are never executed or interpolated in a shell.

use std::sync::LazyLock;

use regex::Regex;
use reqwest::Method;
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::{attribution_lines, clean, pattern};

/// The `rel="next"` target of a `Link` header.
fn next_link(link: &str) -> Option<String> {
    static NEXT: LazyLock<Regex> = LazyLock::new(|| pattern(r#"<([^>]+)>;\s*rel="next""#));
    NEXT.captures(link).map(|c| c[1].to_owned())
}

struct GitHub {
    http: Client,
    api: String,
    repo: String,
    token: String,
}

impl GitHub {
    /// One API call. Returns the JSON body and the `Link` header.
    fn call(
        &self,
        method: Method,
        path: &str,
        payload: Option<&Value>,
    ) -> Result<(Value, String), String> {
        let url = if path.starts_with("http") {
            path.to_owned()
        } else {
            format!("{}{path}", self.api)
        };
        let mut req = self
            .http
            .request(method.clone(), &url)
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(payload) = payload {
            req = req.json(payload);
        }
        let resp = req
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("{method} {url}: {}", e.without_url()))?;
        let link = resp
            .headers()
            .get("link")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = resp
            .text()
            .map_err(|e| format!("{method} {url}: {}", e.without_url()))?;
        Ok((serde_json::from_str(&body).unwrap_or(Value::Null), link))
    }

    /// Every item of a paginated listing.
    fn paged(&self, path: &str) -> Result<Vec<Value>, String> {
        let sep = if path.contains('?') { '&' } else { '?' };
        let mut url = Some(format!("{}{path}{sep}per_page=100", self.api));
        let mut items = Vec::new();
        while let Some(page) = url {
            let (body, link) = self.call(Method::GET, &page, None)?;
            items.extend(body.as_array().cloned().unwrap_or_default());
            url = next_link(&link);
        }
        Ok(items)
    }
}

struct Guard {
    github: GitHub,
    patterns: Vec<Regex>,
    /// Bodies that could not be saved. A failed update is recorded, not
    /// fatal, so a sweep keeps going; the job fails at the end.
    failures: Vec<String>,
}

impl Guard {
    /// Saves the cleaned body, if cleaning changed it.
    fn fix(&mut self, kind: &str, url: &str, body: Option<&str>) {
        let Some(body) = body.filter(|b| !b.is_empty()) else {
            return;
        };
        let cleaned = clean(body, &self.patterns);
        if cleaned == body {
            return;
        }
        match self
            .github
            .call(Method::PATCH, url, Some(&json!({ "body": cleaned })))
        {
            Ok(_) => println!("cleaned {kind}: {url}"),
            Err(e) => {
                println!("::error title=Could not clean {kind}::{e}");
                self.failures.push(url.to_owned());
            }
        }
    }

    /// Whether every commit of the pull request is free of attribution.
    fn check_commits(&self, number: u64) -> Result<bool, String> {
        let mut clean = true;
        for commit in self.github.paged(&format!(
            "/repos/{}/pulls/{number}/commits",
            self.github.repo
        ))? {
            let sha: String = commit["sha"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(7)
                .collect();
            for hit in attribution_lines(
                commit["commit"]["message"].as_str().unwrap_or_default(),
                &self.patterns,
            ) {
                println!(
                    "::error title=AI attribution in commit {sha}::{}",
                    hit.trim()
                );
                clean = false;
            }
        }
        Ok(clean)
    }

    fn run(&mut self, event: &str, ev: &Value) -> Result<bool, String> {
        let repo = self.github.repo.clone();
        let mut ok = true;
        match event {
            "issues" => self.fix(
                "issue",
                ev["issue"]["url"].as_str().unwrap_or_default(),
                ev["issue"]["body"].as_str(),
            ),
            "issue_comment" => self.fix(
                "comment",
                ev["comment"]["url"].as_str().unwrap_or_default(),
                ev["comment"]["body"].as_str(),
            ),
            "pull_request_target" => {
                let pr = &ev["pull_request"];
                let number = pr["number"]
                    .as_u64()
                    .ok_or("the event has no pull request number")?;
                self.fix(
                    "pull request",
                    &format!("/repos/{repo}/issues/{number}"),
                    pr["body"].as_str(),
                );
                ok = self.check_commits(number)?;
            }
            "workflow_dispatch" => {
                for item in self
                    .github
                    .paged(&format!("/repos/{repo}/issues?state=all"))?
                {
                    self.fix(
                        "issue/pr",
                        item["url"].as_str().unwrap_or_default(),
                        item["body"].as_str(),
                    );
                }
                for comment in self
                    .github
                    .paged(&format!("/repos/{repo}/issues/comments"))?
                {
                    self.fix(
                        "comment",
                        comment["url"].as_str().unwrap_or_default(),
                        comment["body"].as_str(),
                    );
                }
            }
            _ => {}
        }
        Ok(ok && self.failures.is_empty())
    }
}

/// Reads the event the workflow was started by and applies the guard.
pub fn run(patterns: Vec<Regex>) -> Result<bool, String> {
    let var = |name: &str| std::env::var(name).map_err(|_| format!("{name} is not set"));
    let event_path = var("GITHUB_EVENT_PATH")?;
    let ev: Value = serde_json::from_str(
        &std::fs::read_to_string(&event_path).map_err(|e| format!("{event_path}: {e}"))?,
    )
    .map_err(|e| format!("{event_path}: {e}"))?;
    let github = GitHub {
        http: Client::builder()
            .user_agent("keyholder-mcp-attribution-guard")
            .build()
            .map_err(|e| e.to_string())?,
        api: std::env::var("GITHUB_API_URL").unwrap_or_else(|_| "https://api.github.com".into()),
        repo: var("GITHUB_REPOSITORY")?,
        token: var("GITHUB_TOKEN")?,
    };
    Guard {
        github,
        patterns,
        failures: Vec::new(),
    }
    .run(&var("GITHUB_EVENT_NAME")?, &ev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_next_link() {
        let link = r#"<https://api.github.com/x?page=2>; rel="next", <https://api.github.com/x?page=9>; rel="last""#;
        assert_eq!(
            next_link(link).as_deref(),
            Some("https://api.github.com/x?page=2")
        );
        assert_eq!(
            next_link(r#"<https://api.github.com/x?page=1>; rel="prev""#),
            None
        );
        assert_eq!(next_link(""), None);
    }
}
