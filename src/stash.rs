//! `keyholder-mcp stash`: hands a value to the running Keyholder session so
//! the agent can use it by reference without ever seeing it.
//!
//! With `--hook` it is a prompt hook for the chat client: it reads the hook's
//! JSON from stdin and, when the user typed `/kh <value>`, keeps the value
//! and blocks the prompt, so the line never reaches the model. Any other
//! prompt passes untouched.

use std::io::Read;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::inbox;

pub const USAGE: &str = "usage: keyholder-mcp stash [--hook]

Hands a value to the Keyholder session of this project and prints the kh://
reference the agent uses in its place. The value is read from stdin (typed
without echo on a terminal), never from an argument.

  --hook   act as a UserPromptSubmit hook of the chat client: when the prompt
           is `/kh <value>`, keep the value and block the prompt, so the
           model never receives it; let every other prompt through

In Claude Code, .claude/settings.json:
  {\"hooks\": {\"UserPromptSubmit\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"keyholder-mcp stash --hook\"}]}]}}";

/// `/kh value`, and the two spellings a chat client gives the server's own
/// command named `kh`: `/keyholder:kh value` and `/mcp__keyholder__kh value`.
///
/// A line the user meant as `/kh` must not reach the model because of how it
/// was typed or pasted, so the match is generous: any letter case, invisible
/// characters before the slash (a paste from a web page often brings one),
/// `:` or `=` instead of the space, the value on the next line, and the
/// command at the start of any line of the prompt, not only the first.
static COMMAND_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern(
        r"(?ims)^[\s\x{feff}\x{200b}-\x{200f}\x{2060}]*/(?:kh|[a-z0-9_.-]+:kh|mcp__[a-z0-9_.-]+__kh)(?:(?:\s+|[:=]\s*)(.*))?\z",
    )
});

/// A `/kh` prompt inside hook input that could not be read as JSON.
static RAW_COMMAND_RE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern(
        r#"(?i)"prompt"\s*:\s*"(?:\\[nrt]|\s)*/(?:kh|[a-z0-9_.-]+:kh|mcp__[a-z0-9_.-]+__kh)\b"#,
    )
});

/// The value in a chat line that hands one over; `None` when the line is
/// anything else. A command with nothing after it gives an empty value.
pub fn typed_value(prompt: &str) -> Option<&str> {
    let caps = COMMAND_RE.captures(prompt)?;
    Some(caps.get(1).map_or("", |m| unquote(m.as_str())))
}

/// Removes one pair of matching quotes around a value typed as `"value"` or
/// `'value'`: the chat passes the argument as written.
pub fn unquote(s: &str) -> &str {
    let s = s.trim();
    for quote in ['"', '\''] {
        if s.len() >= 2 && s.starts_with(quote) && s.ends_with(quote) {
            return &s[1..s.len() - 1];
        }
    }
    s
}

/// The hook's answer that stops the prompt: the reason goes to the user's
/// screen, not to the model, and the typed line is not shown again.
fn block(reason: &str) -> String {
    json!({
        "decision": "block",
        "reason": reason,
        "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "suppressOriginalPrompt": true },
    })
    .to_string()
}

/// What the hook prints for a prompt: `None` lets it through. Once the
/// prompt is a `/kh` line it is always blocked, whatever happens next: a
/// failure to keep the value must not send it to the model instead.
pub async fn hook(input: &str) -> Option<String> {
    // The chat client gives its hooks and its MCP servers the same project
    // directory; that is how this process finds the session.
    let project = std::env::var_os("CLAUDE_PROJECT_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    hook_for(input, project, STARTUP_WAIT).await
}

/// How long the hook waits for a session that is not there yet: a prompt can
/// arrive while the chat client is still starting its MCP servers.
const STARTUP_WAIT: Duration = Duration::from_secs(5);

async fn hook_for(input: &str, project: Option<PathBuf>, wait: Duration) -> Option<String> {
    let Ok(input) = serde_json::from_str::<Value>(input) else {
        // Input this hook cannot read: when it still looks like a /kh line,
        // stopping it costs a retype; letting it through could cost the
        // value.
        return RAW_COMMAND_RE.is_match(input).then(|| {
            block("Keyholder could not read this /kh line, so it kept nothing. Type it again. Nothing was sent to the model.")
        });
    };
    let value = typed_value(input["prompt"].as_str()?)?;
    if value.is_empty() {
        return Some(block(
            "Keyholder: give the value after the command, for example /kh my-value. Nothing was sent to the model.",
        ));
    }
    let dir = project
        .or_else(|| input["cwd"].as_str().map(PathBuf::from))
        .unwrap_or_else(inbox::project_dir);
    Some(block(&match keep(&dir, value, wait).await {
        Ok(kept) => format!(
            "Keyholder kept the value in the vault as {kept}. It was not sent to the model. \
             Now tell the agent what to do with it, by that reference."
        ),
        Err(e) => {
            format!("Keyholder could not keep the value: {e}. Nothing was sent to the model.")
        }
    }))
}

/// Hands the value over and describes where it went: `{{kh://id}} (expires
/// in 1h)`, once per session that took it.
#[cfg(unix)]
async fn keep(dir: &std::path::Path, value: &str, wait: Duration) -> Result<String> {
    let kept = inbox::deliver(dir, value, wait).await?;
    Ok(kept
        .iter()
        .map(|k| format!("{{{{{}}}}} (expires in {})", k.reference, k.ttl))
        .collect::<Vec<_>>()
        .join(" and "))
}

#[cfg(not(unix))]
async fn keep(_dir: &std::path::Path, _value: &str, _wait: Duration) -> Result<String> {
    Err(Error::other(
        "handing a value over from the chat needs Linux, macOS or WSL",
    ))
}

/// The stash subcommand. Returns the process exit code.
pub async fn run(args: &[String]) -> i32 {
    match args {
        [flag] if flag == "--hook" || flag == "-hook" => {
            let mut input = String::new();
            if std::io::stdin().read_to_string(&mut input).is_err() {
                return 0; // not a hook call: let the prompt through
            }
            if let Some(answer) = hook(&input).await {
                println!("{answer}");
            }
            0
        }
        [] => match typed_here().await {
            Ok(kept) => {
                println!("{kept}");
                0
            }
            Err(e) => {
                eprintln!("keyholder-mcp stash: {e}");
                1
            }
        },
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// The direct mode: reads the value here and hands it to the session.
#[cfg(unix)]
async fn typed_here() -> Result<String> {
    let value = read_value()?;
    keep(&inbox::project_dir(), &value, Duration::ZERO).await
}

/// Where no session can take a value, nothing is read: the terminal would
/// show what the user types.
#[cfg(not(unix))]
async fn typed_here() -> Result<String> {
    keep(&inbox::project_dir(), "", Duration::ZERO).await
}

/// Reads the value from stdin: one line, typed without echo when stdin is a
/// terminal.
#[cfg(unix)]
fn read_value() -> Result<String> {
    use std::io::IsTerminal;

    let stdin = std::io::stdin();
    let terminal = stdin.is_terminal();
    let mut line = String::new();
    let read = {
        let _quiet = terminal.then(echo::Off::new);
        if terminal {
            eprint!("Value (not shown): ");
        }
        stdin.read_line(&mut line)
    };
    if terminal {
        eprintln!();
    }
    read.map_err(|e| Error::other(format!("read the value: {e}")))?;
    let value = line.trim_end_matches(['\r', '\n']);
    if value.is_empty() {
        return Err(Error::other("nothing to keep"));
    }
    Ok(value.to_owned())
}

/// Turns the terminal's echo off while a value is typed.
#[cfg(unix)]
mod echo {
    pub struct Off(Option<libc::termios>);

    impl Off {
        pub fn new() -> Self {
            // SAFETY: termios is plain data, so zeroed is a valid value to
            // fill; tcgetattr and tcsetattr only read and write that struct
            // for file descriptor 0, which this process owns.
            unsafe {
                let mut term: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(0, &mut term) != 0 {
                    return Self(None);
                }
                let saved = term;
                term.c_lflag &= !libc::ECHO;
                libc::tcsetattr(0, libc::TCSANOW, &term);
                Self(Some(saved))
            }
        }
    }

    impl Drop for Off {
        fn drop(&mut self) {
            if let Some(saved) = self.0 {
                // SAFETY: restores the settings read above for the same descriptor.
                unsafe { libc::tcsetattr(0, libc::TCSANOW, &saved) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_command_in_its_spellings() {
        for (prompt, want) in [
            ("/kh abc", Some("abc")),
            ("/kh \"segredo qualquer\"", Some("segredo qualquer")),
            ("  /kh   'x y'  ", Some("x y")),
            ("/keyholder:kh abc", Some("abc")),
            ("/mcp__keyholder__kh abc", Some("abc")),
            ("/mcp__my-vault__kh \"a\"", Some("a")),
            ("/kh line one\nline two", Some("line one\nline two")),
            ("/kh", Some("")),
            ("/kh   ", Some("")),
            // However it was typed or pasted, it is still a /kh line.
            ("/KH abc", Some("abc")),
            ("/Keyholder:KH abc", Some("abc")),
            ("\u{feff}/kh abc", Some("abc")),
            ("\u{200b} /kh abc", Some("abc")),
            ("/kh:abc", Some("abc")),
            ("/kh=abc", Some("abc")),
            ("/kh\nabc", Some("abc")),
            ("use this token\n/kh abc", Some("abc")),
            ("/kh a:b=c", Some("a:b=c")),
            ("/khx abc", None),
            ("/keyholder:khx abc", None),
            ("please run /kh abc", None),
            ("kh abc", None),
            ("", None),
        ] {
            assert_eq!(typed_value(prompt), want, "{prompt:?}");
        }
    }

    #[test]
    fn a_kh_line_in_unreadable_input_is_still_stopped() {
        // A lone surrogate, as a chat client may send for half of an emoji,
        // is not valid JSON for this parser.
        let broken = r#"{"prompt":"/kh pw-fake \ud800","cwd":"/x"}"#;
        assert!(serde_json::from_str::<Value>(broken).is_err());
        let answer = block_on(hook_for(broken, None, Duration::ZERO)).expect("blocked");
        assert!(answer.contains("\"decision\":\"block\""), "{answer}");
        assert!(!answer.contains("pw-fake"), "{answer}");
        // Unreadable input that is not a /kh line passes, as before.
        assert_eq!(
            block_on(hook_for(
                r#"{"prompt":"hello \ud800"}"#,
                None,
                Duration::ZERO
            )),
            None
        );
        assert_eq!(
            block_on(hook_for("not json at all", None, Duration::ZERO)),
            None
        );
    }

    #[test]
    fn unquote_removes_one_matching_pair() {
        for (given, want) in [
            ("\"abc\"", "abc"),
            ("'abc'", "abc"),
            ("  abc ", "abc"),
            ("\"abc", "\"abc"),
            ("\"a\"b\"", "a\"b"),
            ("\"\"", ""),
            ("\"", "\""),
        ] {
            assert_eq!(unquote(given), want, "{given:?}");
        }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn other_prompts_pass_untouched() {
        for input in [
            r#"{"prompt":"fix the bug in main.rs"}"#,
            r#"{"prompt":"/help"}"#,
            r#"{"no_prompt":true}"#,
            "not json",
            "",
        ] {
            assert_eq!(
                block_on(hook_for(input, None, Duration::ZERO)),
                None,
                "{input:?}"
            );
        }
    }

    /// A `/kh` line never reaches the model: with no session to take the
    /// value the prompt is still blocked, and the answer does not repeat it.
    #[test]
    fn a_kh_line_is_always_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let input = json!({ "prompt": "/kh zebra-QUARTZ-9917", "cwd": dir.path() }).to_string();
        let answer: Value = serde_json::from_str(
            &block_on(hook_for(&input, None, Duration::ZERO)).expect("blocked"),
        )
        .unwrap();
        assert_eq!(answer["decision"], "block");
        assert_eq!(answer["hookSpecificOutput"]["suppressOriginalPrompt"], true);
        let reason = answer["reason"].as_str().unwrap();
        assert!(reason.contains("Nothing was sent to the model"), "{reason}");
        assert!(
            !answer.to_string().contains("zebra-QUARTZ-9917"),
            "the answer repeated the value: {answer}"
        );

        let empty: Value = serde_json::from_str(
            &block_on(hook_for(r#"{"prompt":"/kh"}"#, None, Duration::ZERO)).expect("blocked"),
        )
        .unwrap();
        assert_eq!(empty["decision"], "block");
    }

    /// The whole path: the hook finds the session of its project, the value
    /// lands in the vault, and the user's screen gets only the reference.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_hook_hands_the_value_to_the_session() {
        use std::sync::Arc;

        use crate::bao::tests::{Vault, start};

        let (cfg, vault) = start(Vault::default()).await;
        let store = Arc::new(
            crate::bao::Store::open(&cfg, "secret", "my-project")
                .await
                .unwrap(),
        );
        let project = tempfile::tempdir().unwrap();
        let inbox =
            inbox::Inbox::open(Arc::clone(&store), Duration::from_secs(600), project.path())
                .unwrap();

        let input =
            json!({ "prompt": "/kh \"segredo qualquer\"", "cwd": project.path() }).to_string();
        let answer: Value = serde_json::from_str(
            &hook_for(&input, None, Duration::ZERO)
                .await
                .expect("blocked"),
        )
        .unwrap();
        let reason = answer["reason"].as_str().unwrap();
        assert_eq!(answer["decision"], "block");
        assert!(
            reason.contains("{{kh://") && reason.contains("expires in 10m"),
            "{reason}"
        );
        assert!(
            !answer.to_string().contains("segredo"),
            "the answer repeated the value: {answer}"
        );

        let listed = store.temporary().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert!(reason.contains(&listed[0].reference), "{reason}");
        let kept: Vec<String> = vault
            .lock()
            .unwrap()
            .cubbyhole
            .values()
            .map(|v| v["value"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            kept,
            ["segredo qualquer"],
            "the value arrives without its quotes"
        );

        // Another project has no session, and neither has this one once the server is gone.
        let elsewhere = tempfile::tempdir().unwrap();
        let err = inbox::deliver(elsewhere.path(), "v", Duration::ZERO)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("no Keyholder session is open"), "{err}");
        drop(inbox);
        let err = inbox::deliver(project.path(), "v", Duration::ZERO)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("no Keyholder session is open"), "{err}");
        assert_eq!(
            vault.lock().unwrap().cubbyhole.len(),
            1,
            "a refused delivery stored nothing"
        );
    }
}
