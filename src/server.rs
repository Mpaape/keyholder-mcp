//! The MCP server: three tools that never return a value. A value the user
//! types in the chat (`/kh`) arrives through [`crate::inbox`], not through
//! the protocol, so the model never receives it.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use rmcp::handler::server::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData as McpError, ServiceExt};
use serde::Serialize;
use serde_json::{Value, json};

use crate::bao::{self, Entry, Status, Store, TempEntry};
use crate::clock::{self, log};
use crate::config::Config;
use crate::error::Error;
use crate::provider::Providers;
use crate::refs::{Ref, RefKind};
use crate::runner::{BoxFuture, Known, Preload, Request, Runner, Session};

/// The version in `--version` and in the MCP handshake. A release build sets
/// `KEYHOLDER_VERSION` to its tag; any other build says so.
pub const VERSION: &str = match option_env!("KEYHOLDER_VERSION") {
    Some(v) => v,
    None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
};

const NO_SESSION: &str = "no session with the vault; a human must renew access outside the chat";

const PROVIDER_NOTE: &str = " Providers are stores outside the vault; their entries are not listed. Use {{ext://provider/entry}} with the entry name the user gives you; add #1 for the first line of the entry or #field for a field of a JSON entry.";

const INSTRUCTIONS: &str = "Keyholder runs commands with credentials you never see. Use references such as \
{{vault://path/KEY}} in keyholder_run; values come back masked. When the user needs to give you a secret, never ask \
them to paste it in the chat: ask them to run `keyholder-mcp stash` in a terminal in the project directory (or, where \
the Keyholder prompt hook is installed, to type /kh <secret> in the chat). Either way the value goes to the vault \
without being shown to you, and keyholder_list then shows its {{kh://id}} reference under temporary.";

const PERSONAL_INSTRUCTIONS: &str = "Keyholder runs commands with credentials you never see. Use references such as \
{{vault://me/keys/NAME}} in keyholder_run; values come back masked. keyholder_list shows the names kept. When a value \
is missing, never ask the user to paste it in the chat: ask them to run `keyholder-mcp set NAME` in a terminal (it asks \
for the value without showing it), then use {{vault://me/keys/NAME}}. Where the Keyholder prompt hook is installed, \
typing /kh <secret> in the chat also works and gives a {{kh://id}} reference for this session.";

const RUN_DESCRIPTION: &str = "Runs an allowed command, without a shell, replacing {{vault://path/KEY}} with the value only at execution time. \
Example: command=curl, args=[\"-H\", \"Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}\", \"https://api.example.com/health\"]. \
Cloud CLIs: credentials=[\"aws:aws/creds/deploy\"] sets AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY and AWS_SESSION_TOKEN from one fresh credential, revoked after the run; credentials=[\"gcp:gcp/roleset/viewer/token\"] gives gcloud an access token. \
files={\"KEY\": \"{{vault://...}}\"} writes the value to a temporary file, and {{file:KEY}} in args or env is that file's path, for tools that take a credential file as an argument (ssh -i, curl --key, curl -K). \
{{kh://id}} is a value the user handed over with /kh; it works wherever {{vault://...}} does. \
{{ext://provider/entry}} is an entry of a password manager or another store the user set up as a provider (see keyholder_list); it works the same way. \
A password a program asks for: stdin=\"{{vault://...}}\\n\" for one that reads it from standard input (docker login --password-stdin, sudo -S); \
askpass=\"{{vault://...}}\" for one that asks through a helper (ssh with a password, sudo -A, git over HTTPS); \
ssh_keys=[\"{{vault://...}}\"] loads a private key into an ssh-agent for this run only, for ssh, scp and git over SSH; \
prompts=[{\"prompt\":\"assword\",\"answer\":\"{{vault://...}}\"}] for a program that asks only on its terminal: the command gets a terminal of its own and the answer is typed when the question appears. \
The output comes back with the values masked, as they are and in base64, hexadecimal and URL encoding. Other transformations are not caught: do not transform or print secrets on purpose.";

/// Where the references of one run are resolved: the vault, when there is
/// a session with it, and the providers the operator defined. The runner
/// knows it only by the `Session` trait.
struct Sources {
    vault: Option<bao::Run>,
    providers: Arc<Providers>,
}

impl Session for Sources {
    fn resolve<'a>(&'a mut self, r: &'a Ref) -> BoxFuture<'a, Result<String, Error>> {
        Box::pin(async move {
            if r.kind == RefKind::External {
                return self.providers.resolve(r).await;
            }
            match &mut self.vault {
                Some(run) => run.resolve(r).await,
                None => Err(Error::other(NO_SESSION)),
            }
        })
    }

    fn finish(&mut self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async move {
            match &mut self.vault {
                Some(run) => run.finish().await,
                None => Vec::new(),
            }
        })
    }
}

#[derive(Serialize)]
struct ListOutput {
    scope: String,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dynamic: Vec<DynamicEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    temporary: Vec<TempEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    providers: Vec<ProviderEntry>,
    note: String,
}

/// A store outside the vault, by name: its entries cannot be listed, only
/// used by the name the user gives.
#[derive(Serialize)]
struct ProviderEntry {
    name: String,
    #[serde(rename = "use")]
    usage: String,
}

/// Describes an allowed dynamic path without reading it (a read would create
/// a credential).
#[derive(Serialize)]
struct DynamicEntry {
    path: String,
    #[serde(rename = "use")]
    usage: String,
}

/// Suggests how to use a dynamic path, from the path shapes of OpenBao's
/// secrets engines.
pub fn dynamic_use(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let n = parts.len();
    // A database engine gives a user and a password made for the run.
    let database = parts.first().is_some_and(|mount| {
        ["database", "db", "postgres", "mysql"]
            .iter()
            .any(|word| mount.contains(word))
    });
    if n >= 3 && database && matches!(parts[n - 2], "creds" | "static-creds") {
        return format!("{{{{bao://{path}#username}}}} and {{{{bao://{path}#password}}}}");
    }
    if n >= 3 && matches!(parts[n - 2], "creds" | "sts") {
        return format!("credentials: [\"aws:{path}\"]");
    }
    // A one-time code, and a certificate issued for a name.
    if n >= 3 && parts[n - 2] == "code" {
        return format!("{{{{bao://{path}#code}}}}");
    }
    if n >= 3 && parts[n - 2] == "issue" {
        return format!(
            "{{{{bao://{path}?common_name=<name>#certificate}}}} and #private_key, from the same answer"
        );
    }
    if n >= 4
        && parts[n - 1] == "token"
        && matches!(
            parts[n - 3],
            "roleset" | "static-account" | "impersonated-account"
        )
    {
        return format!("credentials: [\"gcp:{path}\"]");
    }
    format!("{{{{bao://{path}#<field>}}}}")
}

/// Reads the project's stored values, with their references, for the
/// masker of every run. A value that cannot be read is skipped: masking it
/// is a precaution, and the run itself still reads what it uses.
fn preload_from(store: Arc<Store>) -> Preload {
    Box::new(move || {
        let store = Arc::clone(&store);
        Box::pin(async move {
            let mut known = Vec::new();
            let Ok(entries) = store.list().await else {
                return known;
            };
            for entry in entries {
                let Ok(r) = crate::refs::parse(&entry.reference) else {
                    continue;
                };
                if let Ok(value) = store.resolve(&r).await {
                    known.push((value, entry.reference));
                }
            }
            known
        })
    })
}

pub struct Keyholder {
    cfg: Config,
    vault: bao::Config,
    /// `None` when the session could not be opened; `open_error` says why.
    store: Option<Arc<Store>>,
    open_error: String,
    runner: Option<Runner>,
}

impl Keyholder {
    /// Opens the session. Without one the server still starts:
    /// `keyholder_status` explains why and the other tools fail in a
    /// predictable way.
    pub async fn open(cfg: Config, vault: bao::Config) -> Self {
        let (store, open_error) = match Store::open(&vault, &cfg.mount, &cfg.scope).await {
            Ok(store) => (Some(Arc::new(store)), String::new()),
            Err(_) if !cfg.personal_error.is_empty() => (None, cfg.personal_error.clone()),
            Err(e) if cfg.providers.is_empty() => {
                log(format!("session not opened: {e}"));
                (None, e.to_string())
            }
            Err(e) => {
                log(format!(
                    "no session with the vault ({e}); ext:// references to the providers still work"
                ));
                (None, e.to_string())
            }
        };
        if cfg.scope.is_empty() && store.is_some() {
            log(format!(
                "warning: KEYHOLDER_SCOPE is empty; every reference in mount {:?} is reachable",
                cfg.mount
            ));
        }
        // With providers defined, commands run even without a vault session:
        // their references need none.
        let providers = Arc::new(cfg.providers.clone());
        let runner = (store.is_some() || !providers.is_empty()).then(|| {
            let store = store.clone();
            let preload = store.clone().map(preload_from);
            Runner {
                allow: cfg.allow.clone(),
                scope: cfg.scope.clone(),
                dynamic: cfg.dynamic.iter().cloned().collect::<HashSet<_>>(),
                begin: Box::new(move || {
                    Box::new(Sources {
                        vault: store.as_ref().map(|store| store.begin()),
                        providers: Arc::clone(&providers),
                    }) as Box<dyn Session>
                }),
                timeout: cfg.timeout,
                max_output: 0,
                base_env: None,
                search_path: None,
                helper_program: None,
                preload,
                known: Known::default(),
            }
        });
        Self {
            cfg,
            vault,
            store,
            open_error,
            runner,
        }
    }

    /// Serves MCP over stdio until the client goes away.
    pub async fn serve(self) -> Result<(), String> {
        // The door for values typed in the chat stays open while the server runs.
        #[cfg(unix)]
        let _inbox = self.store.as_ref().and_then(|store| {
            crate::inbox::Inbox::open(
                Arc::clone(store),
                self.cfg.temp_ttl,
                &crate::inbox::project_dir(),
            )
            .inspect_err(|e| log(format!("warning: /kh from the chat is unavailable: {e}")))
            .ok()
        });
        let service = ServiceExt::serve(self, rmcp::transport::stdio())
            .await
            .map_err(|e| e.to_string())?;
        // A client that is done closes stdin; one in a hurry sends a signal.
        // Either way this returns, and the door above is closed behind it.
        tokio::select! {
            ended = service.waiting() => ended.map(drop).map_err(|e| e.to_string()),
            () = stop_signal() => Ok(()),
        }
    }

    async fn status(&self) -> Result<Status, Error> {
        match &self.store {
            Some(store) => store.status().await,
            None => {
                let mut st = bao::probe(&self.vault, &self.cfg.mount, &self.cfg.scope).await;
                st.session_error = self.open_error.clone();
                Ok(st)
            }
        }
    }

    async fn list(&self) -> Result<ListOutput, Error> {
        let providers: Vec<ProviderEntry> = self
            .cfg
            .providers
            .names()
            .map(|name| ProviderEntry {
                name: name.to_owned(),
                usage: format!("{{{{ext://{name}/<entry>}}}}"),
            })
            .collect();
        let Some(store) = &self.store else {
            if providers.is_empty() {
                return Err(Error::other(NO_SESSION));
            }
            return Ok(ListOutput {
                scope: self.cfg.scope.clone(),
                entries: Vec::new(),
                dynamic: Vec::new(),
                temporary: Vec::new(),
                providers,
                note: PROVIDER_NOTE.trim_start().to_owned(),
            });
        };
        let mut out = ListOutput {
            scope: self.cfg.scope.clone(),
            entries: store.list().await?,
            dynamic: self
                .cfg
                .dynamic
                .iter()
                .map(|p| DynamicEntry {
                    path: p.clone(),
                    usage: dynamic_use(p),
                })
                .collect(),
            // A session whose policy has no cubbyhole simply has none.
            temporary: store.temporary().await.unwrap_or_default(),
            providers,
            note: "Use {{vault://path/KEY}} in the args, env or files of keyholder_run.".into(),
        };
        if !out.providers.is_empty() {
            out.note += PROVIDER_NOTE;
        }
        if !out.dynamic.is_empty() {
            out.note += " Dynamic paths are read when the command runs and revoked after it; use them through credentials or {{bao://path#field}}.";
        }
        if !out.temporary.is_empty() {
            out.note += " Temporary values were handed over by the user in the chat; use them as {{kh://id}} before they expire.";
        }
        Ok(out)
    }

    async fn run(
        &self,
        args: Option<serde_json::Map<String, Value>>,
    ) -> Result<crate::runner::Output, Error> {
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| Error::other(NO_SESSION))?;
        let req: Request = serde_json::from_value(Value::Object(args.unwrap_or_default()))
            .map_err(|e| Error::other(format!("invalid arguments: {e}")))?;
        let start = Instant::now();
        let ran = runner.run(&req).await;
        // Audit: command, references and result. Never values or arguments.
        let (refs, exit, status) = match &ran {
            Ok(out) => (out.refs_used.as_slice(), out.exit_code, "ok".to_owned()),
            Err(f) => (f.refs_used.as_slice(), 0, format!("error: {}", f.error)),
        };
        log(format!(
            "audit cmd={:?} refs=[{}] exit={exit} dur={} status={status}",
            req.command,
            refs.join(" "),
            clock::short(start.elapsed())
        ));
        ran.map_err(|f| f.error)
    }
}

/// Resolves when the process is asked to stop.
pub(crate) async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match (
            signal(SignalKind::interrupt()),
            signal(SignalKind::terminate()),
        ) {
            (Ok(mut interrupt), Ok(mut terminate)) => {
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = terminate.recv() => {}
                }
            }
            // Without handlers the default action stops the process anyway.
            _ => std::future::pending().await,
        }
    }
    #[cfg(not(unix))]
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn empty_schema() -> serde_json::Map<String, Value> {
    object(json!({ "type": "object", "properties": {}, "additionalProperties": false }))
}

fn run_schema() -> serde_json::Map<String, Value> {
    let strings = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    let map = |description: &str| json!({ "type": "object", "additionalProperties": { "type": "string" }, "description": description });
    object(json!({
        "type": "object",
        "required": ["command"],
        "additionalProperties": false,
        "properties": {
            "command": { "type": "string", "description": "name of an allowed command, without a path or placeholders, for example curl or aws" },
            "args": strings("arguments; may contain {{vault://path/KEY}}, {{bao://path#field}} or {{kh://id}}, and {{file:VAR}} for the path of a file declared in files"),
            "env": map("extra variables for the process; values may contain placeholders, including {{file:VAR}}"),
            "files": map("variables that receive the path of a temporary file holding the value; values may contain placeholders; the file is deleted after the run; {{file:VAR}} in args or env is that same path"),
            "credentials": strings("cloud credentials set the way each CLI expects: aws:<path> (AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY, AWS_SESSION_TOKEN) or gcp:<path> (gcloud access token file), for example aws:aws/creds/deploy"),
            "stdin": { "type": "string", "description": "text for the command's standard input; may contain placeholders; end it with \\n when the program reads a line, as docker login --password-stdin and sudo -S do" },
            "askpass": {
                "description": "the answer for a program that asks for a password through a helper instead of taking it as an argument: ssh (password or key passphrase), sudo -A, git over HTTPS. A string answers every question; a list answers by a word of the question, for example [{\"prompt\":\"Username\",\"answer\":\"ci-bot\"},{\"prompt\":\"Password\",\"answer\":\"{{vault://my-project/git/TOKEN}}\"}]",
                "oneOf": [
                    { "type": "string" },
                    { "type": "array", "items": {
                        "type": "object",
                        "required": ["answer"],
                        "additionalProperties": false,
                        "properties": {
                            "prompt": { "type": "string", "description": "a word of the question, in any letter case; empty or absent answers every question" },
                            "answer": { "type": "string", "description": "the answer; may contain placeholders" }
                        }
                    } }
                ]
            },
            "prompts": {
                "type": "array",
                "description": "answers for a program that asks on its terminal and nowhere else (no flag, variable, standard input or helper). The command runs on a terminal of its own; when its output shows the word in prompt, the answer is typed, followed by Enter. An answer with a placeholder is typed only after the program turned echo off, as programs do before reading a password. stdout and stderr come back together, as stdout. Linux, macOS and WSL",
                "items": {
                    "type": "object",
                    "required": ["prompt", "answer"],
                    "additionalProperties": false,
                    "properties": {
                        "prompt": { "type": "string", "description": "a word of the question as the program prints it, in any letter case, for example assword" },
                        "answer": { "type": "string", "description": "what to type; may contain placeholders" }
                    }
                }
            },
            "ssh_keys": strings("private keys, as placeholders, loaded into an ssh-agent that exists only for this run; ssh, scp, rsync and git over SSH then use them without the key ever being a file. A passphrase, if the key has one, goes in askpass. Linux, macOS and WSL"),
        }
    }))
}

/// The schemas above are written as JSON objects.
fn object(v: Value) -> serde_json::Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "keyholder_status",
            "Vault and session status: sealed or not, remaining token TTL and policies. Never returns tokens or secret values.",
            Arc::new(empty_schema()),
        ),
        Tool::new(
            "keyholder_list",
            "Lists the vault:// references in the project scope, the dynamic paths (cloud credentials) the agent may use and the temporary kh:// values the user handed over. Returns names only, never values.",
            Arc::new(empty_schema()),
        ),
        Tool::new("keyholder_run", RUN_DESCRIPTION, Arc::new(run_schema())),
    ]
}

/// A tool result: the structured value, or the error as text the agent can
/// read. Errors never carry a secret value.
fn tool_result<T: Serialize>(result: Result<T, Error>) -> CallToolResult {
    let value = result.and_then(|v| {
        serde_json::to_value(v).map_err(|e| Error::other(format!("encode result: {e}")))
    });
    match value {
        Ok(v) => CallToolResult::structured(v),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e.to_string())]),
    }
}

impl ServerHandler for Keyholder {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("keyholder-mcp", VERSION))
            .with_instructions(if self.cfg.personal {
                PERSONAL_INSTRUCTIONS
            } else {
                INSTRUCTIONS
            })
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(tools()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        tools().into_iter().find(|t| t.name == name)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let result = match request.name.as_ref() {
            "keyholder_status" => tool_result(self.status().await),
            "keyholder_list" => tool_result(self.list().await),
            "keyholder_run" => tool_result(self.run(request.arguments).await),
            other => {
                return Err(McpError::invalid_params(
                    format!("unknown tool: {other}"),
                    None,
                ));
            }
        };
        Ok(result.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_use_by_path_shape() {
        assert_eq!(
            dynamic_use("aws/creds/deploy"),
            "credentials: [\"aws:aws/creds/deploy\"]"
        );
        assert_eq!(
            dynamic_use("aws/sts/deploy"),
            "credentials: [\"aws:aws/sts/deploy\"]"
        );
        assert_eq!(
            dynamic_use("gcp/roleset/viewer/token"),
            "credentials: [\"gcp:gcp/roleset/viewer/token\"]"
        );
        assert_eq!(
            dynamic_use("pki/issue/agent"),
            "{{bao://pki/issue/agent?common_name=<name>#certificate}} and #private_key, from the same answer"
        );
        assert_eq!(
            dynamic_use("totp/code/my-app"),
            "{{bao://totp/code/my-app#code}}"
        );
        assert_eq!(
            dynamic_use("database/creds/readonly"),
            "{{bao://database/creds/readonly#username}} and {{bao://database/creds/readonly#password}}"
        );
        assert_eq!(
            dynamic_use("transit/sign/key"),
            "{{bao://transit/sign/key#<field>}}"
        );
    }

    /// With no session, a provider's entry still resolves and a vault
    /// reference says what is missing.
    #[tokio::test]
    async fn providers_work_without_a_vault_session() {
        let program = crate::testutil::helper_dir()
            .join(format!("kh-helper{}", std::env::consts::EXE_SUFFIX));
        let command = json!([program.to_string_lossy(), "provider", "{key}"]).to_string();
        let providers =
            Providers::from_vars([("KEYHOLDER_PROVIDER_TOOL".to_owned(), command)]).unwrap();
        let mut sources = Sources {
            vault: None,
            providers: Arc::new(providers),
        };
        let entry = Ref::external("tool/work/github", "1");
        assert_eq!(
            sources.resolve(&entry).await.unwrap(),
            "pw-fake-from-a-provider"
        );
        let stored = Ref::stored("my-project/dev", "API_TOKEN");
        assert_eq!(
            sources.resolve(&stored).await.unwrap_err().to_string(),
            NO_SESSION
        );
        assert!(sources.finish().await.is_empty());
    }

    #[test]
    fn run_schema_requires_only_the_command() {
        let schema = run_schema();
        assert_eq!(schema["required"], json!(["command"]));
        for field in [
            "command",
            "args",
            "env",
            "files",
            "credentials",
            "stdin",
            "askpass",
            "ssh_keys",
            "prompts",
        ] {
            assert!(schema["properties"].get(field).is_some(), "{field}");
        }
    }
}
