//! Keeps AI attribution out of the repository: out of commit messages, and
//! out of the issues, pull requests and comments on GitHub.
//!
//! ```text
//! attribution-guard commit-msg <message file>   the git commit-msg hook
//! attribution-guard claude-hook                 a Claude Code PreToolUse hook (Bash)
//! attribution-guard                             the GitHub workflow (feature "github")
//! ```
//!
//! The two local forms only read text and need no network, so they build
//! without the HTTP client. What counts as attribution is in `patterns.txt`,
//! compiled into the binary.

#[cfg(feature = "github")]
mod github;

use std::io::Read;
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

/// One case-insensitive expression per line.
const PATTERNS: &str = include_str!("../patterns.txt");

/// Compiles a pattern written in this tool. Each one is a constant that the
/// tests exercise, so whether it compiles cannot depend on any input.
#[allow(clippy::expect_used)]
pub(crate) fn pattern(re: &str) -> Regex {
    Regex::new(re).expect("a constant pattern of this tool")
}

/// Footer blocks some tools append, with the separator line before them.
static FOOTER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\n*(?:-{3,}\s*\n)?\s*(?:🤖\s*)?_?Generated (?:with|by) \[Claude Code\]\([^)]*\)_?[^\n]*\s*$",
    )
});

/// One case-insensitive expression per line; `#` starts a comment.
fn load_patterns(text: &str) -> Result<Vec<Regex>, String> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            Regex::new(&format!("(?i){line}")).map_err(|e| format!("pattern {line:?}: {e}"))
        })
        .collect()
}

/// The patterns of this repository.
fn patterns() -> Result<Vec<Regex>, String> {
    load_patterns(PATTERNS)
}

fn matches(patterns: &[Regex], line: &str) -> bool {
    patterns.iter().any(|p| p.is_match(line))
}

/// The body without attribution footers and lines. A body with nothing to
/// remove comes back byte for byte.
#[cfg_attr(not(any(test, feature = "github")), allow(dead_code))]
pub(crate) fn clean(body: &str, patterns: &[Regex]) -> String {
    let mut out = body.to_owned();
    loop {
        let next = FOOTER.replace(&out, "").into_owned();
        if next == out {
            break;
        }
        out = next;
    }
    let lines: Vec<&str> = out.split('\n').collect();
    let kept: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| !matches(patterns, l))
        .collect();
    if out == body && kept.len() == lines.len() {
        return body.to_owned();
    }
    let joined = kept.join("\n");
    let trimmed = joined.trim_end();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}\n")
    }
}

/// The lines of a text that carry attribution.
pub(crate) fn attribution_lines<'a>(message: &'a str, patterns: &[Regex]) -> Vec<&'a str> {
    message
        .split('\n')
        .filter(|l| matches(patterns, l))
        .collect()
}

/// The git `commit-msg` hook: `Ok(false)` when the message carries
/// attribution. Lines git treats as comments are not part of the message.
fn commit_msg(path: &str) -> Result<bool, String> {
    let message = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let message: String = message
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let hits = attribution_lines(&message, &patterns()?);
    if hits.is_empty() {
        return Ok(true);
    }
    eprintln!("commit-msg: AI attribution is not allowed in this repository:");
    for hit in hits {
        eprintln!("  {hit}");
    }
    Ok(false)
}

/// Commands that publish text: a commit or tag message, or a body sent
/// through the GitHub CLI.
const PUBLISHING: [&str; 6] = [
    "git commit",
    "git tag",
    "gh pr",
    "gh issue",
    "gh api",
    "gh release",
];

/// Options that name a file whose content becomes the message or the body.
static BODY_FILE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?:-F|--file|--body-file|--input|--notes-file)[= ]+([^ ;&|]+)"));

/// The attribution lines a shell command would publish: in its own text, or
/// in a file it passes as a message or body. Empty for any other command.
fn published_attribution(command: &str, patterns: &[Regex]) -> Vec<String> {
    if !PUBLISHING.iter().any(|p| command.contains(p)) {
        return Vec::new();
    }
    let mut text = command.to_owned();
    for file in BODY_FILE.captures_iter(command) {
        if let Some(path) = file.get(1)
            && let Ok(content) = std::fs::read_to_string(path.as_str())
        {
            text.push('\n');
            text.push_str(&content);
        }
    }
    attribution_lines(&text, patterns)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The Claude Code PreToolUse hook for Bash: reads the tool call from stdin
/// and refuses a command that would publish attribution. `Ok(false)` blocks.
fn claude_hook() -> Result<bool, String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("read the hook input: {e}"))?;
    // Anything that is not a Bash tool call is none of this hook's business.
    let call: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let command = call["tool_input"]["command"].as_str().unwrap_or_default();
    let hits = published_attribution(command, &patterns()?);
    if hits.is_empty() {
        return Ok(true);
    }
    eprintln!("Blocked: AI attribution is not allowed in this repository. Remove it and retry:");
    for hit in hits {
        eprintln!("  {hit}");
    }
    Ok(false)
}

#[cfg(feature = "github")]
fn workflow() -> Result<bool, String> {
    github::run(patterns()?)
}

#[cfg(not(feature = "github"))]
fn workflow() -> Result<bool, String> {
    Err("built without the \"github\" feature; use commit-msg or claude-hook".into())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // The code that makes a hook refuse: git reads any failure, Claude Code
    // blocks the tool call on 2.
    let (outcome, refusal) = match args.as_slice() {
        // Run as a hook file, git also passes the path of that file first.
        ["commit-msg", .., message] => (commit_msg(message), 1),
        ["claude-hook"] => (claude_hook(), 2),
        [] => (workflow(), 1),
        _ => {
            eprintln!("usage: attribution-guard [commit-msg <message file> | claude-hook]");
            return ExitCode::from(64);
        }
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(refusal),
        Err(e) => {
            println!("::error title=Attribution guard::{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patterns() -> Vec<Regex> {
        super::patterns().expect("patterns.txt compiles")
    }

    /// The texts below must not be attribution themselves where this file is
    /// read as plain text, so the marker words are put together here.
    fn footer(link: &str) -> String {
        format!("Generated with [{} Code]({link})", "Claude")
    }

    fn trailer(who: &str) -> String {
        format!("Co-authored-by: {who} <x@example.com>")
    }

    #[test]
    fn a_clean_body_is_untouched() {
        for body in [
            "Fixes the sealed-vault message.\n\nDetails here.",
            "no trailing newline",
            "trailing spaces   \n\n",
            "",
        ] {
            assert_eq!(clean(body, &patterns()), body, "{body:?}");
        }
    }

    #[test]
    fn removes_footers_and_trailers() {
        let p = patterns();
        let body = format!(
            "Adds the thing.\n\n---\n🤖 {}\n",
            footer("https://example.com/code")
        );
        assert_eq!(clean(&body, &p), "Adds the thing.\n");
        let body = format!(
            "Adds the thing.\n\n{}\nSigned-off-by: A Person <a@example.com>",
            trailer("Claude")
        );
        assert_eq!(
            clean(&body, &p),
            "Adds the thing.\n\nSigned-off-by: A Person <a@example.com>\n"
        );
        let body = format!(
            "See https://{}/code/session_0123 for context\nReal line",
            "claude.ai"
        );
        assert_eq!(clean(&body, &p), "Real line\n");
        let body = format!("_{}_", footer("https://x").replace("with", "by"));
        assert_eq!(clean(&body, &p), "");
    }

    #[test]
    fn finds_attribution_in_commit_messages() {
        let p = patterns();
        let copilot = format!("  {}", trailer("GitHub Copilot").to_lowercase());
        let session = format!("{}-Session: abc", "Claude");
        let msg = format!("exec: audit after exit\n\nbody\n\n{copilot}\n{session}");
        assert_eq!(
            attribution_lines(&msg, &p),
            [copilot.as_str(), session.as_str()]
        );
        assert!(attribution_lines(&format!("{}\nplain", trailer("A Person")), &p).is_empty());
    }

    #[test]
    fn the_commit_hook_reads_the_message_without_its_comments() {
        let dir = std::env::temp_dir().join(format!("kh-guard-msg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("MSG");
        let path = file.to_str().unwrap();
        std::fs::write(
            &file,
            format!("Adds the thing\n\n# {}\n", trailer("Claude")),
        )
        .unwrap();
        assert!(
            commit_msg(path).unwrap(),
            "a commented line is not part of the message"
        );
        std::fs::write(&file, format!("Adds the thing\n\n{}\n", trailer("Claude"))).unwrap();
        assert!(!commit_msg(path).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            commit_msg(path).is_err(),
            "a missing file is an error, not a pass"
        );
    }

    #[test]
    fn only_publishing_commands_are_checked() {
        let p = patterns();
        let trailer = trailer("Claude");
        assert!(published_attribution(&format!("echo '{trailer}'"), &p).is_empty());
        let commit = format!("git {} -m 'x\n\n{trailer}'", "commit");
        assert_eq!(published_attribution(&commit, &p).len(), 1);
        let plain = format!("git {} -m 'plain message'", "commit");
        assert!(published_attribution(&plain, &p).is_empty());
    }

    #[test]
    fn a_body_file_is_read_too() {
        let p = patterns();
        let dir = std::env::temp_dir().join(format!("kh-guard-body-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("body.md");
        std::fs::write(&file, format!("Summary\n\n{}\n", footer("https://x"))).unwrap();
        for option in ["--body-file ", "--body-file=", "-F "] {
            let command = format!("gh {} create --title x {option}{}", "pr", file.display());
            assert_eq!(published_attribution(&command, &p).len(), 1, "{command}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
