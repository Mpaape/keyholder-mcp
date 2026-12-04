//! khcall is a minimal MCP client for keyholder-mcp. It starts the server over
//! stdio, makes one or more calls in that single session and prints each
//! result as JSON. It exists for debugging and for the executable tutorials;
//! agents use their own MCP client.
//!
//! ```text
//! khcall [-server keyholder-mcp] -tools
//! khcall [-server keyholder-mcp] <call> ['<json arguments>'] [<call> ...]
//! ```
//!
//! A call is a tool name, or one of:
//!
//! - `+wait=<duration>` (for example `+wait=6s`) pauses between two calls of
//!   the same session, to show what happens when the token expires
//!   mid-session;
//! - `+typed=<line>` is the user typing a line in the chat: it goes through
//!   the prompt hook (`<server> stash --hook`) exactly as the chat client
//!   would send it, and the hook's answer is printed. `+typed=/kh my-value`
//!   hands a value over.
//!
//! `kh://LAST` in the arguments of a call stands for the reference the last
//! `/kh` line was kept as, which is new on every run.
//!
//! One session means one server process, so a wrapped token is unwrapped once
//! for all the calls. The server inherits khcall's environment (`BAO_ADDR`,
//! `BAO_WRAPPING_TOKEN`, `KEYHOLDER_*`). Exit status: 0 when every call
//! succeeds, 1 when a call reports an error, 2 on a usage or protocol error.

use std::process::ExitCode;
use std::time::Duration;

use keyholder_mcp::clock::parse_duration;
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ContentBlock};
use rmcp::transport::TokioChildProcess;
use serde_json::{Map, Value};

const USAGE: &str = "usage: khcall [-server cmd] -tools | <call> ['<json arguments>'] [<call> ...]
  <call> is a tool name, +wait=<duration>, or +typed=<line the user types in the chat>
  -server string
    \tserver command to start (default \"keyholder-mcp\")
  -tools
    \tlist the server's tools and exit";

/// Stands for the reference the last `/kh` line was kept as.
const LAST: &str = "kh://LAST";

#[derive(Debug, PartialEq)]
enum Call {
    Tool {
        name: String,
        args: Map<String, Value>,
    },
    /// The user typing a line in the chat.
    Typed(String),
    Wait(Duration),
}

#[derive(Debug, PartialEq)]
struct Options {
    server: String,
    list_tools: bool,
    calls: Vec<Call>,
}

fn parse(argv: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        server: "keyholder-mcp".into(),
        list_tools: false,
        calls: Vec::new(),
    };
    let mut i = 0;
    // Flags come first, as in `khcall -server ./bin -tools`.
    while let Some(arg) = argv
        .get(i)
        .map(|a| a.trim_start_matches('-'))
        .filter(|_| argv[i].starts_with('-'))
    {
        i += 1;
        match arg {
            "tools" => opts.list_tools = true,
            "server" => {
                opts.server = argv.get(i).ok_or("-server needs a command")?.clone();
                i += 1;
            }
            _ if arg.starts_with("server=") => opts.server = arg["server=".len()..].to_owned(),
            _ => return Err(format!("unknown flag -{arg}")),
        }
    }
    opts.calls = parse_calls(&argv[i..])?;
    if !opts.list_tools && opts.calls.is_empty() {
        return Err(String::new());
    }
    Ok(opts)
}

/// Reads `<call> [<json object>]` pairs: an argument that starts with `{` is
/// the JSON of the call before it.
fn parse_calls(argv: &[String]) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    for a in argv {
        if a.trim_start().starts_with('{') {
            let (name, args) = match calls.last_mut() {
                Some(Call::Tool { name, args }) => (name, args),
                _ => return Err("JSON arguments before any tool name".into()),
            };
            *args = serde_json::from_str(a)
                .map_err(|e| format!("arguments of {name} must be a JSON object: {e}"))?;
        } else if let Some(d) = a.strip_prefix("+wait=") {
            calls.push(Call::Wait(
                parse_duration(d).ok_or_else(|| format!("invalid wait {a:?}"))?,
            ));
        } else if let Some(line) = a.strip_prefix("+typed=") {
            calls.push(Call::Typed(line.to_owned()));
        } else {
            calls.push(Call::Tool {
                name: a.clone(),
                args: Map::new(),
            });
        }
    }
    Ok(calls)
}

/// Sorts object keys at every level, so the output does not depend on the
/// order the server happened to write them in.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> =
                map.into_iter().map(|(k, v)| (k, sorted(v))).collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

/// Replaces `kh://LAST` in every string of the arguments.
fn with_last(v: Value, last: &str) -> Value {
    match v {
        Value::String(s) => Value::String(s.replace(LAST, last)),
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|i| with_last(i, last)).collect())
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, with_last(v, last)))
                .collect(),
        ),
        other => other,
    }
}

/// The first `kh://id` in a text.
fn find_reference(text: &str) -> Option<String> {
    let start = text.find("kh://")?;
    let id: String = text[start + 5..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "_.@-".contains(*c))
        .collect();
    (!id.is_empty()).then(|| format!("kh://{id}"))
}

/// Runs the prompt hook the way the chat client does when the user submits
/// a line: the hook's JSON on stdin, its decision on stdout. Returns what the
/// user's screen shows when the hook blocks the line, `None` when it lets the
/// line through.
async fn typed(server: &str, line: &str) -> Result<Option<String>, String> {
    use tokio::io::AsyncWriteExt;
    let cwd = std::env::current_dir().map_err(|e| format!("current directory: {e}"))?;
    let input =
        serde_json::json!({ "hook_event_name": "UserPromptSubmit", "prompt": line, "cwd": cwd });
    let mut hook = tokio::process::Command::new(server)
        .args(["stash", "--hook"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("start the prompt hook: {e}"))?;
    let Some(mut stdin) = hook.stdin.take() else {
        return Err("prompt hook: started without its input pipe".into());
    };
    stdin
        .write_all(input.to_string().as_bytes())
        .await
        .map_err(|e| format!("prompt hook: {e}"))?;
    drop(stdin);
    let out = hook
        .wait_with_output()
        .await
        .map_err(|e| format!("prompt hook: {e}"))?;
    let answer: Value = match serde_json::from_slice(&out.stdout) {
        Ok(v) => v,
        Err(_) => return Ok(None),
    };
    Ok((answer["decision"] == "block")
        .then(|| answer["reason"].as_str().unwrap_or_default().to_owned()))
}

fn text_of(content: &[ContentBlock]) -> Vec<String> {
    content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect()
}

#[tokio::main]
async fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse(&argv) {
        Ok(opts) => opts,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("khcall: {msg}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(opts).await {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            eprintln!("khcall: {msg}");
            ExitCode::from(2)
        }
    }
}

async fn run(opts: Options) -> Result<u8, String> {
    // The server's stderr, its log and audit trail, goes to ours.
    let transport = TokioChildProcess::new(tokio::process::Command::new(&opts.server))
        .map_err(|e| format!("connect: {e}"))?;
    let client = ().serve(transport).await.map_err(|e| format!("connect: {e}"))?;

    let mut status = 0;
    if opts.list_tools {
        let mut names: Vec<String> = client
            .list_all_tools()
            .await
            .map_err(|e| format!("list tools: {e}"))?
            .into_iter()
            .map(|t| t.name.into_owned())
            .collect();
        names.sort();
        names.iter().for_each(|n| println!("{n}"));
    } else {
        let many = opts.calls.len() > 1;
        let mut last = LAST.to_owned();
        for call in opts.calls {
            match call {
                Call::Wait(d) => tokio::time::sleep(d).await,
                Call::Tool { name, args } => {
                    if many {
                        println!("### {name}");
                    }
                    let args = with_last(Value::Object(args), &last);
                    let args = args.as_object().cloned().unwrap_or_default();
                    let params = CallToolRequestParams::new(name).with_arguments(args);
                    let res = client
                        .call_tool(params)
                        .await
                        .map_err(|e| format!("call: {e}"))?;
                    if res.is_error == Some(true) {
                        text_of(&res.content)
                            .iter()
                            .for_each(|t| println!("error: {t}"));
                        status = 1;
                        continue;
                    }
                    let out = sorted(res.structured_content.unwrap_or(Value::Null));
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&out)
                            .map_err(|e| format!("encode result: {e}"))?
                    );
                }
                Call::Typed(line) => {
                    if many {
                        println!("### typed in the chat");
                    }
                    match typed(&opts.server, &line).await? {
                        // The hook let the line through: the model would get it.
                        None => println!("(sent to the model as typed)"),
                        Some(answer) => {
                            if let Some(reference) = find_reference(&answer) {
                                last = reference;
                            }
                            println!("{answer}");
                        }
                    }
                }
            }
        }
    }
    // Best effort: the session is over either way.
    let _ = client.cancel().await;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_calls_in_order() {
        let opts = parse(&argv(&[
            "-server",
            "./srv",
            "keyholder_status",
            "+wait=6s",
            "+typed=/kh x y",
            "keyholder_run",
            r#"{"command":"curl"}"#,
        ]))
        .unwrap();
        assert_eq!(opts.server, "./srv");
        assert_eq!(
            opts.calls,
            [
                Call::Tool {
                    name: "keyholder_status".into(),
                    args: Map::new()
                },
                Call::Wait(Duration::from_secs(6)),
                Call::Typed("/kh x y".into()),
                Call::Tool {
                    name: "keyholder_run".into(),
                    args: json!({"command": "curl"}).as_object().unwrap().clone()
                },
            ]
        );
    }

    #[test]
    fn refuses_bad_command_lines() {
        assert!(parse(&argv(&[])).is_err());
        assert!(parse(&argv(&[r#"{"a":1}"#])).is_err());
        assert!(parse(&argv(&["+wait=6s", r#"{"a":1}"#])).is_err());
        assert!(parse(&argv(&["tool", "{not json"])).is_err());
        assert!(parse(&argv(&["+wait=soon"])).is_err());
        assert!(parse(&argv(&["-nope"])).is_err());
        assert!(parse(&argv(&["-tools"])).unwrap().list_tools);
    }

    #[test]
    fn sorts_keys_and_fills_the_last_reference() {
        let v = sorted(json!({"b": 1, "a": {"d": [{"z": 1, "y": 2}], "c": 3}}));
        assert_eq!(
            serde_json::to_string(&v).unwrap(),
            r#"{"a":{"c":3,"d":[{"y":2,"z":1}]},"b":1}"#
        );
        let v = with_last(
            json!({"args": ["Bearer {{kh://LAST}}"], "n": 1}),
            "kh://abc23456",
        );
        assert_eq!(v, json!({"args": ["Bearer {{kh://abc23456}}"], "n": 1}));
        assert_eq!(
            find_reference("Reference: {{kh://abc23456}}\n").as_deref(),
            Some("kh://abc23456")
        );
        assert_eq!(find_reference("nothing"), None);
    }
}
