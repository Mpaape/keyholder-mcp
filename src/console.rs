//! `keyholder-mcp console`: a page in your browser for what you would
//! otherwise do with the `bao` command line. Sign in to the vault (a token,
//! a user and password, LDAP or AppRole), keep values in the project, give
//! the agent a session and the lines to configure its client, and hand a
//! value to a running session.
//!
//! It listens on 127.0.0.1 only. The address it prints carries a launch
//! key, exchanged for a cookie the browser keeps for this run. Every request
//! must name this console as its host (no other site can reach it through
//! DNS), and every form carries a token of this run. The person's vault
//! token stays in this process's memory; one the console got by logging in
//! is revoked at sign-out and when the console stops, one the person pasted
//! is left as it was. A value you type is sent to the vault and never shown
//! again: no page carries one back.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tokio::sync::Mutex;

use crate::bao::{self, Login, Store};
use crate::clock::{self, log};
use crate::refs;

mod page;

use page::{Lang, Notice, csrf_field, escape, field, snippet};

const USAGE: &str = "usage: keyholder-mcp console [--port N] [--no-browser]";
const COOKIE: &str = "kh_console";
const LANG_COOKIE: &str = "kh_lang";
/// How long a wrapped session token waits to be used: time to paste it
/// into the client and start it.
const WRAP_TTL: Duration = Duration::from_secs(15 * 60);

/// What a session for the agent was issued with, shown once.
struct Issued {
    token: String,
    policies: Vec<String>,
    ttl: String,
    allow: String,
}

struct Console {
    port: u16,
    launch: String,
    cookie: String,
    csrf: String,
    /// The settings the console started with, from the same variables as
    /// the server: the defaults of the sign-in form.
    base: bao::Config,
    scope: String,
    mount: String,
    allow: String,
    signed: Mutex<Option<Arc<Store>>>,
    /// Whether the console logged in for the token it holds. Only such a
    /// token is revoked at the end: a token the person pasted is theirs.
    owned: Mutex<bool>,
    notice: Mutex<Option<Notice>>,
    issued: Mutex<Option<Issued>>,
}

fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("random key: {e}"))?;
    Ok(buf.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    }))
}

/// Runs the console until Ctrl-C.
pub async fn run(args: &[String]) -> i32 {
    let mut port = 0u16;
    let mut browser = true;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--port" => match rest.next().and_then(|p| p.parse().ok()) {
                Some(p) => port = p,
                None => {
                    eprintln!("{USAGE}");
                    return 2;
                }
            },
            "--no-browser" => browser = false,
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
    }
    match serve(port, browser).await {
        Ok(()) => 0,
        Err(e) => {
            log(format!("console: {e}"));
            1
        }
    }
}

async fn serve(port: u16, browser: bool) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| format!("listen on 127.0.0.1:{port}: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("listen: {e}"))?
        .port();
    let var = |name: &str| std::env::var(name).unwrap_or_default().trim().to_owned();
    let mut base = bao::Config::from_env();
    // Signing in happens on the page; nothing from the environment logs in.
    base.token = None;
    base.wrapping_token = None;
    base.login = None;
    base.auth_mount = None;
    let mount = match var("KEYHOLDER_KV_MOUNT") {
        m if m.is_empty() => "secret".to_owned(),
        m => m,
    };
    let console = Arc::new(Console::new(
        port,
        base,
        var("KEYHOLDER_SCOPE").trim_matches('/').to_owned(),
        mount,
        var("KEYHOLDER_ALLOW"),
    )?);
    // The personal vault signs in on its own, with the person's token kept
    // on this machine; signing out leaves that token as it is.
    if let Some(saved) = crate::local::wanted() {
        let store = crate::local::admin(&saved)
            .await
            .map_err(|e| format!("personal vault: {e}"))?;
        *console.signed.lock().await = Some(Arc::new(store));
    }
    let url = format!("http://127.0.0.1:{port}/?k={}", console.launch);
    println!("Keyholder console: {url}");
    println!("Open it in your browser. Ctrl-C stops the console and signs you out.");
    if browser {
        open_browser(&url);
    }
    let app = app(Arc::clone(&console));
    let shutdown = async { crate::server::stop_signal().await };
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|e| format!("serve: {e}"));
    if let Some(store) = console.signed.lock().await.take()
        && *console.owned.lock().await
    {
        store.revoke_self().await;
        log("console: signed out of the vault; its token was revoked");
    }
    served
}

/// The pages and the forms they post to.
fn app(console: Arc<Console>) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/console.css", get(css))
        .route("/favicon.svg", get(favicon))
        .route("/signin", post(sign_in))
        .route("/signout", post(sign_out))
        .route("/secrets/put", post(put_secret))
        .route("/secrets/remove", post(remove_secret))
        .route("/session", post(issue_session))
        .route("/handover", post(hand_over))
        .with_state(console)
}

/// Asks the system to open the page; the printed address works anyway.
fn open_browser(url: &str) {
    let tries: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&["open"]]
    } else if cfg!(windows) {
        &[&["explorer"]]
    } else {
        &[&["wslview"], &["xdg-open"]]
    };
    for program in tries {
        let mut command = std::process::Command::new(program[0]);
        command
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if command.spawn().is_ok() {
            return;
        }
    }
}

/// Headers every answer carries: nothing is cached, nothing is loaded from
/// elsewhere, the page cannot be framed.
fn guarded(status: StatusCode, content_type: &str, body: String) -> Response {
    let mut response = (status, body).into_response();
    let h = response.headers_mut();
    let mut set = |name: header::HeaderName, value: &'static str| {
        h.insert(name, HeaderValue::from_static(value));
    };
    set(header::CACHE_CONTROL, "no-store");
    set(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
    );
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::X_FRAME_OPTIONS, "DENY");
    if let Ok(v) = HeaderValue::from_str(content_type) {
        h.insert(header::CONTENT_TYPE, v);
    }
    response
}

fn see_other(location: &str, cookies: &[String]) -> Response {
    let mut response = guarded(StatusCode::SEE_OTHER, "text/plain", String::new());
    let h = response.headers_mut();
    if let Ok(v) = HeaderValue::from_str(location) {
        h.insert(header::LOCATION, v);
    }
    for cookie in cookies {
        if let Ok(v) = HeaderValue::from_str(cookie) {
            h.append(header::SET_COOKIE, v);
        }
    }
    response
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

/// Equal without telling, by its timing, how much of it matched.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

impl Console {
    fn new(
        port: u16,
        base: bao::Config,
        scope: String,
        mount: String,
        allow: String,
    ) -> Result<Self, String> {
        Ok(Self {
            port,
            launch: random_hex(24)?,
            cookie: random_hex(32)?,
            csrf: random_hex(32)?,
            base,
            scope,
            mount,
            allow,
            signed: Mutex::new(None),
            owned: Mutex::new(false),
            notice: Mutex::new(None),
            issued: Mutex::new(None),
        })
    }

    fn lang(&self, headers: &HeaderMap) -> Lang {
        match cookie(headers, LANG_COOKIE) {
            Some("pt") => Lang::Pt,
            Some("en") => Lang::En,
            _ => Lang::from_header(
                headers
                    .get(header::ACCEPT_LANGUAGE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default(),
            ),
        }
    }

    /// The request names this console as its host: a page of another site
    /// that resolves its own name to 127.0.0.1 does not.
    fn host_ok(&self, headers: &HeaderMap) -> bool {
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        host == format!("127.0.0.1:{}", self.port) || host == format!("localhost:{}", self.port)
    }

    fn origin_ok(&self, headers: &HeaderMap) -> bool {
        match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            None => true,
            Some(origin) => {
                origin == format!("http://127.0.0.1:{}", self.port)
                    || origin == format!("http://localhost:{}", self.port)
            }
        }
    }

    fn has_cookie(&self, headers: &HeaderMap) -> bool {
        cookie(headers, COOKIE).is_some_and(|c| same(c, &self.cookie))
    }

    /// Checks a form: host, origin, the browser's cookie and the token of
    /// this run. The refusal is a page saying why.
    fn check_form(&self, headers: &HeaderMap, form: &HashMap<String, String>) -> Option<Response> {
        let lang = self.lang(headers);
        let token_ok = form.get("csrf").is_some_and(|t| same(t, &self.csrf));
        if self.host_ok(headers) && self.origin_ok(headers) && self.has_cookie(headers) && token_ok
        {
            return None;
        }
        Some(refused(lang))
    }

    async fn tell(&self, ok: bool, text: impl Into<String>) {
        *self.notice.lock().await = Some(Notice {
            ok,
            text: text.into(),
        });
    }
}

fn refused(lang: Lang) -> Response {
    let body = page::document(
        lang,
        lang.t("Open the console from its address", "Abra o console pelo endereço dele"),
        None,
        false,
        "",
        lang.t(
            "<p>This browser has not opened the console yet, or the request came from another page. Open the address <code>keyholder-mcp console</code> printed in its terminal.</p>",
            "<p>Este navegador ainda não abriu o console, ou o pedido veio de outra página. Abra o endereço que o <code>keyholder-mcp console</code> mostrou no terminal.</p>",
        ),
    );
    guarded(StatusCode::FORBIDDEN, "text/html; charset=utf-8", body)
}

async fn css() -> Response {
    guarded(
        StatusCode::OK,
        "text/css; charset=utf-8",
        page::CSS.to_owned(),
    )
}

async fn favicon() -> Response {
    guarded(StatusCode::OK, "image/svg+xml", page::FAVICON.to_owned())
}

async fn home(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let lang = c.lang(&headers);
    if !c.host_ok(&headers) {
        return refused(lang);
    }
    if let Some(key) = query.get("k") {
        if !same(key, &c.launch) {
            return refused(lang);
        }
        // A page that sets the cookie and then moves on to the console. A
        // redirect would do the same in one step, but a browser does not
        // send a strict cookie on a redirect that a typed address started.
        let mut response = guarded(
            StatusCode::OK,
            "text/html; charset=utf-8",
            "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url=/\"><title>Keyholder</title></head><body><p><a href=\"/\">Keyholder console</a></p></body></html>\n".to_owned(),
        );
        if let Ok(v) = HeaderValue::from_str(&format!(
            "{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/",
            c.cookie
        )) {
            response.headers_mut().insert(header::SET_COOKIE, v);
        }
        return response;
    }
    if let Some(choice) = query.get("lang") {
        let value = if choice == "pt" { "pt" } else { "en" };
        return see_other(
            "/",
            &[format!(
                "{LANG_COOKIE}={value}; SameSite=Strict; Path=/; Max-Age=31536000"
            )],
        );
    }
    if !c.has_cookie(&headers) {
        return refused(lang);
    }
    let notice = c.notice.lock().await.take();
    let signed = c.signed.lock().await.clone();
    let (title, body) = match &signed {
        None => (
            lang.t("Sign in to the vault", "Entrar no cofre"),
            sign_in_page(
                &c,
                lang,
                query.get("method").map_or("token", String::as_str),
            ),
        ),
        Some(store) => (
            lang.t("Your project in the vault", "Seu projeto no cofre"),
            dashboard(&c, lang, store).await,
        ),
    };
    let html = page::document(
        lang,
        title,
        notice.as_ref(),
        signed.is_some(),
        &c.csrf,
        &body,
    );
    guarded(StatusCode::OK, "text/html; charset=utf-8", html)
}

/// The ways to sign in: a link for each, and the form of the chosen one.
fn sign_in_page(c: &Console, lang: Lang, method: &str) -> String {
    let methods = [
        ("token", lang.t("Token", "Token")),
        ("userpass", lang.t("User and password", "Usuário e senha")),
        ("ldap", "LDAP"),
        ("approle", "AppRole"),
    ];
    let method = methods
        .iter()
        .find(|(id, _)| *id == method)
        .map_or("token", |(id, _)| id);
    let mut html = String::new();
    let _ = write!(
        html,
        "<p>{}</p><nav aria-label=\"{}\"><ul class=\"methods\">",
        lang.t(
            "Sign in with an account of the vault that may write the project's secrets and create tokens. The console keeps the token in memory only; one it got by logging in is revoked when you sign out or stop the console.",
            "Entre com uma conta do cofre que possa gravar os segredos do projeto e criar tokens. O console guarda o token só na memória; um que ele obteve fazendo login é revogado quando você sai ou para o console.",
        ),
        lang.t("Sign-in method", "Método de login"),
    );
    for (id, label) in methods {
        let current = if id == method {
            " aria-current=\"page\""
        } else {
            ""
        };
        let _ = write!(
            html,
            "<li><a href=\"/?method={id}\"{current}>{label}</a></li>"
        );
    }
    html.push_str("</ul></nav>");
    let _ = write!(
        html,
        "<form method=\"post\" action=\"/signin\">{}<input type=\"hidden\" name=\"method\" value=\"{method}\"><fieldset><legend>{}</legend>",
        csrf_field(&c.csrf),
        lang.t("Credentials", "Credenciais"),
    );
    match method {
        "userpass" | "ldap" => {
            html.push_str(&field(
                "username",
                lang.t("User", "Usuário"),
                "text",
                "",
                "",
                true,
            ));
            html.push_str(&field(
                "password",
                lang.t("Password", "Senha"),
                "password",
                "",
                "",
                true,
            ));
            html.push_str(&field(
                "auth_mount",
                lang.t("Login path", "Caminho do login"),
                "text",
                method,
                lang.t(
                    "Where the method is enabled in the vault; leave as is if unsure.",
                    "Onde o método está habilitado no cofre; deixe como está se não souber.",
                ),
                false,
            ));
        }
        "approle" => {
            html.push_str(&field("role_id", "Role ID", "text", "", "", true));
            html.push_str(&field("secret_id", "Secret ID", "password", "", "", true));
            html.push_str(&field(
                "auth_mount",
                lang.t("Login path", "Caminho do login"),
                "text",
                "approle",
                lang.t(
                    "Where the method is enabled in the vault; leave as is if unsure.",
                    "Onde o método está habilitado no cofre; deixe como está se não souber.",
                ),
                false,
            ));
        }
        _ => {
            html.push_str(&field(
                "token",
                lang.t("Vault token", "Token do cofre"),
                "password",
                "",
                lang.t(
                    "For a first try with a dev server: root-dev.",
                    "Para experimentar com um servidor dev: root-dev.",
                ),
                true,
            ));
        }
    }
    let _ = write!(
        html,
        "</fieldset><fieldset><legend>{}</legend>{}{}{}</fieldset><button type=\"submit\">{}</button></form>",
        lang.t("Vault and project", "Cofre e projeto"),
        field("addr", lang.t("Vault address", "Endereço do cofre"), "url", &c.base.addr, "", true),
        field(
            "project",
            lang.t("Project", "Projeto"),
            "text",
            &c.scope,
            lang.t("The path of the project's secrets in the vault, as in KEYHOLDER_SCOPE: my-project.", "O caminho dos segredos do projeto no cofre, como em KEYHOLDER_SCOPE: my-project."),
            true,
        ),
        field(
            "kv_mount",
            lang.t("Secrets engine", "Engine de segredos"),
            "text",
            &c.mount,
            lang.t("The KV version 2 mount, as in KEYHOLDER_KV_MOUNT.", "O mount KV versão 2, como em KEYHOLDER_KV_MOUNT."),
            true,
        ),
        lang.t("Sign in", "Entrar"),
    );
    let _ = write!(
        html,
        "<p class=\"hint\">{}</p>",
        lang.t(
            "Signing in through a browser (OIDC) or another method: use the vault's own web UI, at /ui/ of its address, then sign in here with a token from it.",
            "Login pelo navegador (OIDC) ou outro método: use a interface web do próprio cofre, em /ui/ do endereço dele, e entre aqui com um token de lá.",
        ),
    );
    html
}

async fn dashboard(c: &Console, lang: Lang, store: &Store) -> String {
    let mut html = String::new();
    // Where you are.
    let status = store.status().await;
    let who = store.whoami().await;
    let _ = write!(
        html,
        "<section aria-labelledby=\"where\"><h2 id=\"where\">{}</h2><dl class=\"facts\">",
        lang.t("Where you are", "Onde você está")
    );
    let mut fact = |label: &str, value: &str| {
        let _ = write!(html, "<dt>{}</dt><dd>{}</dd>", escape(label), escape(value));
    };
    match &status {
        Ok(st) => {
            fact(lang.t("Vault", "Cofre"), &st.addr);
            fact(lang.t("Version", "Versão"), &st.version);
            fact(
                lang.t("State", "Estado"),
                if st.sealed {
                    lang.t("sealed", "selado")
                } else {
                    lang.t("unsealed", "aberto")
                },
            );
        }
        Err(e) => fact(lang.t("Vault", "Cofre"), &e.to_string()),
    }
    if let Ok((name, policies)) = &who {
        fact(lang.t("Signed in as", "Conectado como"), name);
        fact(lang.t("Policies", "Políticas"), &policies.join(", "));
    }
    fact(
        lang.t("Project", "Projeto"),
        &format!("{}/{}", store.mount(), store.scope()),
    );
    html.push_str("</dl></section>");

    // A session just issued, shown this once.
    if let Some(issued) = c.issued.lock().await.take() {
        html.push_str(&issued_section(c, lang, store, &issued));
    }

    // The project's secrets: names only.
    let _ = write!(
        html,
        "<section aria-labelledby=\"secrets\"><h2 id=\"secrets\">{}</h2><p class=\"hint\">{}</p>",
        lang.t("Secrets of the project", "Segredos do projeto"),
        lang.t(
            "Names only. A value is never shown here, and the agent uses each one by its reference.",
            "Só os nomes. Um valor nunca aparece aqui, e o agente usa cada um pela referência.",
        ),
    );
    match store.list().await {
        Ok(entries) if entries.is_empty() => {
            let _ = write!(
                html,
                "<p>{}</p>",
                lang.t("Nothing stored yet.", "Nada guardado ainda.")
            );
        }
        Ok(entries) => {
            let _ = write!(
                html,
                "<table><caption class=\"hint\">{}</caption><thead><tr><th scope=\"col\">{}</th><th scope=\"col\">{}</th><th scope=\"col\"><span class=\"skip\">{}</span></th></tr></thead><tbody>",
                lang.t(
                    "References the agent can use",
                    "Referências que o agente pode usar"
                ),
                lang.t("Reference", "Referência"),
                lang.t("Version", "Versão"),
                lang.t("Remove", "Remover"),
            );
            for entry in entries {
                let Ok(r) = refs::parse(&entry.reference) else {
                    continue;
                };
                let label = format!("{{{{{}}}}}", entry.reference);
                let _ = write!(
                    html,
                    "<tr><td><code>{}</code></td><td>{}</td><td><form method=\"post\" action=\"/secrets/remove\">{}<input type=\"hidden\" name=\"path\" value=\"{}\"><input type=\"hidden\" name=\"key\" value=\"{}\"><button class=\"quiet\" type=\"submit\" aria-label=\"{} {}\">{}</button></form></td></tr>",
                    escape(&label),
                    entry.version,
                    csrf_field(&c.csrf),
                    escape(&r.path),
                    escape(&r.key),
                    lang.t("Remove", "Remover"),
                    escape(&entry.reference),
                    lang.t("Remove", "Remover"),
                );
            }
            html.push_str("</tbody></table>");
        }
        Err(e) => {
            let _ = write!(html, "<p role=\"alert\">{}</p>", escape(&e.to_string()));
        }
    }
    let _ = write!(
        html,
        "<form method=\"post\" action=\"/secrets/put\">{}<fieldset><legend>{}</legend>{}{}{}</fieldset><button type=\"submit\">{}</button></form></section>",
        csrf_field(&c.csrf),
        lang.t("Keep a value", "Guardar um valor"),
        field(
            "path",
            lang.t("Where, inside the project", "Onde, dentro do projeto"),
            "text",
            "dev",
            lang.t(
                "For example dev or prod/db. Empty: the project itself.",
                "Por exemplo dev ou prod/db. Vazio: o próprio projeto."
            ),
            false,
        ),
        field(
            "key",
            lang.t("Name", "Nome"),
            "text",
            "",
            lang.t(
                "Letters, digits, _ . @ and -, as in API_TOKEN.",
                "Letras, dígitos, _ . @ e -, como em API_TOKEN."
            ),
            true,
        ),
        field(
            "value",
            lang.t("Value", "Valor"),
            "password",
            "",
            lang.t(
                "Sent to the vault and not shown again. Replaces the value of the same name.",
                "Enviado ao cofre e não mostrado de novo. Substitui o valor de mesmo nome."
            ),
            true,
        ),
        lang.t("Keep it", "Guardar"),
    );

    // A session for the agent.
    let policy = if store.scope().is_empty() {
        String::new()
    } else {
        format!("{}-read", store.scope().replace('/', "-"))
    };
    let allow = if c.allow.is_empty() { "curl" } else { &c.allow };
    let _ = write!(
        html,
        "<section aria-labelledby=\"session\"><h2 id=\"session\">{}</h2><p class=\"hint\">{}</p><form method=\"post\" action=\"/session\">{}<fieldset><legend>{}</legend>{}{}{}{}</fieldset><button type=\"submit\">{}</button></form></section>",
        lang.t("A session for the agent", "Uma sessão para o agente"),
        lang.t(
            "Writes a policy that reads and lists this project only, creates a token with it for the time you choose, and gives you the token wrapped: it works once, within 15 minutes, in the MCP server you start with it.",
            "Grava uma política que só lê e lista este projeto, cria um token com ela pelo tempo que você escolher e entrega o token embrulhado: ele funciona uma vez, em até 15 minutos, no servidor MCP que você iniciar com ele.",
        ),
        csrf_field(&c.csrf),
        lang.t("Session", "Sessão"),
        field(
            "policy",
            lang.t("Policy name", "Nome da política"),
            "text",
            &policy,
            lang.t("Written with the project's read rules; an existing one of the same name is replaced.", "Gravada com as regras de leitura do projeto; uma existente com o mesmo nome é substituída."),
            true,
        ),
        field(
            "extra",
            lang.t("More policies", "Mais políticas"),
            "text",
            "",
            lang.t("Optional, separated by commas: for the engines that make credentials on request.", "Opcional, separadas por vírgula: para os engines que criam credenciais na hora."),
            false,
        ),
        field(
            "ttl",
            lang.t("Lasts", "Dura"),
            "text",
            "8h",
            lang.t("Then every call fails until you issue a new one: 30m, 8h, 7d.", "Depois disso toda chamada falha até você emitir outra: 30m, 8h, 7d."),
            true,
        ),
        field(
            "allow",
            lang.t("Commands the agent may run", "Comandos que o agente pode rodar"),
            "text",
            allow,
            lang.t("For KEYHOLDER_ALLOW, separated by commas.", "Para KEYHOLDER_ALLOW, separados por vírgula."),
            true,
        ),
        lang.t("Issue the session", "Emitir a sessão"),
    );

    // A value for a session that is running.
    let _ = write!(
        html,
        "<section aria-labelledby=\"handover\"><h2 id=\"handover\">{}</h2><p class=\"hint\">{}</p>",
        lang.t("Hand a value to a running agent", "Entregar um valor a um agente rodando"),
        lang.t(
            "The same as /kh in the chat, for any client: the value goes to the Keyholder server of the project, which keeps it in its session for a while and gives back a reference to tell the agent.",
            "O mesmo que /kh no chat, para qualquer cliente: o valor vai para o servidor Keyholder do projeto, que o guarda na sessão dele por um tempo e devolve uma referência para você passar ao agente.",
        ),
    );
    if cfg!(unix) {
        let dir = crate::inbox::project_dir();
        let _ = write!(
            html,
            "<form method=\"post\" action=\"/handover\">{}<fieldset><legend>{}</legend>{}{}</fieldset><button type=\"submit\">{}</button></form>",
            csrf_field(&c.csrf),
            lang.t("Value", "Valor"),
            field(
                "dir",
                lang.t(
                    "Project directory of the agent",
                    "Diretório do projeto do agente"
                ),
                "text",
                &dir.to_string_lossy(),
                lang.t(
                    "Where the chat client was started.",
                    "Onde o cliente de chat foi iniciado."
                ),
                true,
            ),
            field(
                "value",
                lang.t("Value", "Valor"),
                "password",
                "",
                lang.t("Not shown again.", "Não é mostrado de novo."),
                true,
            ),
            lang.t("Hand it over", "Entregar"),
        );
    } else {
        let _ = write!(
            html,
            "<p>{}</p>",
            lang.t(
                "Linux, macOS and WSL only: on Windows run the agent and Keyholder in WSL.",
                "Só Linux, macOS e WSL: no Windows rode o agente e o Keyholder no WSL.",
            )
        );
    }
    html.push_str("</section>");
    html
}

/// The token of a new session and the lines that give it to each client.
fn issued_section(c: &Console, lang: Lang, store: &Store, issued: &Issued) -> String {
    let mut html = String::new();
    let _ = write!(
        html,
        "<section aria-labelledby=\"issued\"><h2 id=\"issued\" tabindex=\"-1\">{}</h2><p>{}</p>",
        lang.t("Your session is ready", "Sua sessão está pronta"),
        lang.t(
            "Shown this once. Put the token in the environment of the terminal that starts your chat client, then start it within 15 minutes. The client configuration reads it from there, so no file holds it.",
            "Mostrado só desta vez. Coloque o token no ambiente do terminal que inicia o seu cliente de chat e inicie-o em até 15 minutos. A configuração do cliente lê o token de lá, então nenhum arquivo o guarda.",
        ),
    );
    let mut env = vec![
        ("BAO_ADDR".to_owned(), store.addr().to_owned()),
        ("KEYHOLDER_SCOPE".to_owned(), store.scope().to_owned()),
        ("KEYHOLDER_ALLOW".to_owned(), issued.allow.clone()),
    ];
    if store.mount() != "secret" {
        env.push(("KEYHOLDER_KV_MOUNT".to_owned(), store.mount().to_owned()));
    }
    if let Some(ca) = &c.base.ca_cert {
        env.push(("BAO_CACERT".to_owned(), ca.to_string_lossy().into_owned()));
    }
    snippet(
        &mut html,
        lang.t(
            "1. In the terminal (bash, zsh)",
            "1. No terminal (bash, zsh)",
        ),
        &format!("export BAO_WRAPPING_TOKEN={}", issued.token),
    );
    let _ = write!(
        html,
        "<p class=\"hint\">{} {} · {} {}</p>",
        lang.t("Policies:", "Políticas:"),
        escape(&issued.policies.join(", ")),
        lang.t("lasts", "dura"),
        escape(&issued.ttl),
    );
    let json_env = |token: &str| {
        let mut lines: Vec<String> = env
            .iter()
            .map(|(k, v)| format!("        \"{k}\": {}", serde_json::Value::String(v.clone())))
            .collect();
        lines.insert(1, format!("        \"BAO_WRAPPING_TOKEN\": \"{token}\""));
        lines.join(",\n")
    };
    snippet(
        &mut html,
        lang.t(
            "2. Claude Code: .mcp.json in the project",
            "2. Claude Code: .mcp.json no projeto",
        ),
        &format!(
            "{{\n  \"mcpServers\": {{\n    \"keyholder\": {{\n      \"type\": \"stdio\",\n      \"command\": \"keyholder-mcp\",\n      \"env\": {{\n{}\n      }}\n    }}\n  }}\n}}",
            json_env("${BAO_WRAPPING_TOKEN}")
        ),
    );
    snippet(
        &mut html,
        lang.t("Or Cursor: .cursor/mcp.json", "Ou Cursor: .cursor/mcp.json"),
        &format!(
            "{{\n  \"mcpServers\": {{\n    \"keyholder\": {{\n      \"type\": \"stdio\",\n      \"command\": \"keyholder-mcp\",\n      \"env\": {{\n{}\n      }}\n    }}\n  }}\n}}",
            json_env("${env:BAO_WRAPPING_TOKEN}")
        ),
    );
    let toml: String = env
        .iter()
        .map(|(k, v)| format!("{k} = {}\n", serde_json::Value::String(v.clone())))
        .collect();
    snippet(
        &mut html,
        lang.t(
            "Or Codex: ~/.codex/config.toml",
            "Ou Codex: ~/.codex/config.toml",
        ),
        &format!(
            "[mcp_servers.keyholder]\ncommand = \"keyholder-mcp\"\nenv_vars = [\"BAO_WRAPPING_TOKEN\"]\n\n[mcp_servers.keyholder.env]\n{toml}"
        ),
    );
    let _ = write!(
        html,
        "<p class=\"hint\">{}</p></section>",
        lang.t(
            "To renew access later, issue a new session here and restart the client with it.",
            "Para renovar o acesso depois, emita uma nova sessão aqui e reinicie o cliente com ela.",
        )
    );
    html
}

fn get_field<'a>(form: &'a HashMap<String, String>, name: &str) -> &'a str {
    form.get(name).map_or("", |v| v.trim())
}

async fn sign_in(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    let method = get_field(&form, "method");
    let mut cfg = c.base.clone();
    let addr = get_field(&form, "addr");
    if !addr.is_empty() {
        cfg.addr = addr.trim_end_matches('/').to_owned();
    }
    let auth_mount = get_field(&form, "auth_mount");
    cfg.auth_mount = (!auth_mount.is_empty()).then(|| auth_mount.to_owned());
    // The value of a password field is used as typed: spaces may be part of it.
    let raw = |name: &str| form.get(name).cloned().unwrap_or_default();
    match method {
        "userpass" | "ldap" => {
            cfg.login = Some(Login::Password {
                username: get_field(&form, "username").to_owned(),
                password: raw("password"),
            });
            if cfg.auth_mount.is_none() {
                cfg.auth_mount = Some(method.to_owned());
            }
        }
        "approle" => {
            cfg.login = Some(Login::AppRole {
                role_id: get_field(&form, "role_id").to_owned(),
                secret_id: Some(raw("secret_id")),
            });
        }
        _ => cfg.token = Some(get_field(&form, "token").to_owned()),
    }
    let project = get_field(&form, "project").trim_matches('/');
    let mount = match get_field(&form, "kv_mount").trim_matches('/') {
        "" => "secret",
        m => m,
    };
    let back = format!("/?method={method}");
    if project.is_empty() || refs::valid_path(project).is_err() {
        c.tell(
            false,
            lang.t(
                "Name the project: the path of its secrets, such as my-project.",
                "Diga o projeto: o caminho dos segredos dele, como my-project.",
            ),
        )
        .await;
        return see_other(&back, &[]);
    }
    let opened = match Store::open(&cfg, mount, project).await {
        // A token is only known to work once the vault says whose it is.
        Ok(store) => store.whoami().await.map(|_| store),
        Err(e) => Err(e),
    };
    match opened {
        Ok(store) => {
            log(format!(
                "console: signed in to {} ({method}) for {mount}/{project}",
                cfg.addr
            ));
            *c.signed.lock().await = Some(Arc::new(store));
            *c.owned.lock().await = method != "token";
            c.tell(true, lang.t("Signed in.", "Você entrou.")).await;
            see_other("/", &[])
        }
        Err(e) => {
            c.tell(false, e.to_string()).await;
            see_other(&back, &[])
        }
    }
}

async fn signed(c: &Console) -> Option<Arc<Store>> {
    c.signed.lock().await.clone()
}

async fn sign_out(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    let owned = std::mem::take(&mut *c.owned.lock().await);
    if let Some(store) = c.signed.lock().await.take()
        && owned
    {
        store.revoke_self().await;
    }
    c.issued.lock().await.take();
    c.tell(
        true,
        if owned {
            lang.t(
                "Signed out; the token of this sign-in was revoked.",
                "Você saiu; o token deste login foi revogado.",
            )
        } else {
            lang.t(
                "Signed out. The token you gave is still valid: it is yours, and the console leaves it as it was.",
                "Você saiu. O token que você deu continua válido: ele é seu, e o console o deixa como estava.",
            )
        },
    )
    .await;
    see_other("/", &[])
}

/// The full path of a secret from the part inside the project.
fn in_project(scope: &str, path: &str) -> String {
    let path = path.trim().trim_matches('/');
    match (scope.is_empty(), path.is_empty()) {
        (true, _) => path.to_owned(),
        (false, true) => scope.to_owned(),
        (false, false) => format!("{scope}/{path}"),
    }
}

async fn put_secret(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    let Some(store) = signed(&c).await else {
        return see_other("/", &[]);
    };
    let path = in_project(store.scope(), get_field(&form, "path"));
    let key = get_field(&form, "key");
    let value = form.get("value").map_or("", String::as_str);
    match store.put_value(&path, key, value).await {
        Ok(()) => {
            let reference = refs::Ref::stored(&path, key).to_string();
            c.tell(
                true,
                format!(
                    "{} {{{{{reference}}}}}",
                    lang.t("Kept. The agent uses it as", "Guardado. O agente usa como")
                ),
            )
            .await;
        }
        Err(e) => c.tell(false, e.to_string()).await,
    }
    see_other("/#notice", &[])
}

async fn remove_secret(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    let Some(store) = signed(&c).await else {
        return see_other("/", &[]);
    };
    let (path, key) = (get_field(&form, "path"), get_field(&form, "key"));
    match store.remove_value(path, key).await {
        Ok(()) => {
            c.tell(
                true,
                format!("{} vault://{path}/{key}", lang.t("Removed:", "Removido:")),
            )
            .await;
        }
        Err(e) => c.tell(false, e.to_string()).await,
    }
    see_other("/#notice", &[])
}

async fn issue_session(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    let Some(store) = signed(&c).await else {
        return see_other("/", &[]);
    };
    let fail = |text: String| async {
        c.tell(false, text).await;
        see_other("/#notice", &[])
    };
    let Some(ttl) = clock::parse_duration(get_field(&form, "ttl")).filter(|d| !d.is_zero()) else {
        return fail(
            lang.t(
                "The duration is a number and a unit: 30m, 8h, 7d.",
                "A duração é um número e uma unidade: 30m, 8h, 7d.",
            )
            .to_owned(),
        )
        .await;
    };
    let policy = get_field(&form, "policy");
    if let Err(e) = store.write_policy(policy, &store.read_policy()).await {
        return fail(e.to_string()).await;
    }
    let mut policies = vec![policy.to_owned()];
    for extra in get_field(&form, "extra").split(',') {
        let extra = extra.trim();
        if !extra.is_empty() && !policies.iter().any(|p| p == extra) {
            policies.push(extra.to_owned());
        }
    }
    let allow: Vec<&str> = get_field(&form, "allow")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    match store.issue_session(&policies, ttl, WRAP_TTL).await {
        Ok(token) => {
            log(format!(
                "console: issued a session for {} with policies {}, lasting {}",
                store.scope(),
                policies.join(","),
                clock::short(ttl)
            ));
            *c.issued.lock().await = Some(Issued {
                token,
                policies,
                ttl: clock::short(ttl),
                allow: allow.join(","),
            });
            c.tell(
                true,
                lang.t(
                    "Session issued: the token and the lines for your client are below.",
                    "Sessão emitida: o token e as linhas para o seu cliente estão abaixo.",
                ),
            )
            .await;
            see_other("/#issued", &[])
        }
        Err(e) => fail(e.to_string()).await,
    }
}

async fn hand_over(
    State(c): State<Arc<Console>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    if let Some(refusal) = c.check_form(&headers, &form) {
        return refusal;
    }
    let lang = c.lang(&headers);
    if signed(&c).await.is_none() {
        return see_other("/", &[]);
    }
    let dir = PathBuf::from(get_field(&form, "dir"));
    let value = form.get("value").map_or("", String::as_str);
    if value.is_empty() {
        c.tell(false, lang.t("The value is empty.", "O valor está vazio."))
            .await;
        return see_other("/#notice", &[]);
    }
    #[cfg(unix)]
    let result = crate::inbox::deliver(&dir, value, Duration::from_secs(2)).await;
    #[cfg(not(unix))]
    let result: crate::error::Result<Vec<String>> = {
        let _ = dir;
        Err(crate::error::Error::other("Linux, macOS and WSL only"))
    };
    match result {
        #[cfg(unix)]
        Ok(kept) => {
            let refs: Vec<String> = kept
                .iter()
                .map(|k| format!("{{{{{}}}}} ({})", k.reference, k.ttl))
                .collect();
            c.tell(
                true,
                format!(
                    "{} {}",
                    lang.t(
                        "Kept in the agent's session. Tell the agent to use",
                        "Guardado na sessão do agente. Diga ao agente para usar",
                    ),
                    refs.join(", ")
                ),
            )
            .await;
        }
        #[cfg(not(unix))]
        Ok(_) => {}
        Err(e) => c.tell(false, e.to_string()).await,
    }
    see_other("/#notice", &[])
}

#[cfg(test)]
mod tests;
