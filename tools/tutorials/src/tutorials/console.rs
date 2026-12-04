//! The console: the page in the browser where the person signs in to the
//! vault, keeps values in the project and gives the agent a session. Here
//! curl plays the browser: it opens the address the console printed, posts
//! the same forms a person fills in, and reads the message each page shows.
//! At the end every page the console served is searched for the values that
//! were typed into it.

use std::sync::LazyLock;

use regex::Regex;

use crate::harness::{Case, Cmd, Ctx, Result, Tutorial};

pub const TUTORIAL: Tutorial = Tutorial {
    name: "console",
    about: "the console in the browser: sign in four ways, keep a value, issue a session the agent uses",
    needs: &["curl"],
    env: &[
        ("KEYHOLDER_SCOPE", "my-project"),
        ("KEYHOLDER_ALLOW", "curl"),
    ],
    image: None,
    dev_vault: true,
    prepare: None,
    setup,
    cases: &[
        Case {
            id: "01-sign-in",
            run: sign_in,
        },
        Case {
            id: "02-secrets",
            run: secrets,
        },
        Case {
            id: "03-session",
            run: session,
        },
        Case {
            id: "04-other-logins",
            run: other_logins,
        },
    ],
};

const PORT: u16 = 18300;
/// The person's password in the vault, and the values typed into the
/// console. All fake.
const PASSWORD: &str = "pw-fake-ana";
const STORED: &str = "tok-fake-kept-from-the-console";
const SECOND: &str = "pw-fake-db-from-the-console";

/// What the person may do: write the project's secrets, write policies and
/// create tokens. An account for a person, not for the agent.
const ADMIN_POLICY: &str = r#"path "secret/data/my-project/*" { capabilities = ["create", "read", "update", "delete"] }
path "secret/metadata/my-project" { capabilities = ["list"] }
path "secret/metadata/my-project/*" { capabilities = ["list", "read", "delete"] }
path "sys/policies/acl/my-project-read" { capabilities = ["create", "update", "read"] }
path "auth/token/create-orphan" { capabilities = ["create", "update", "sudo"] }
"#;

static NOTICE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"role="(?:status|alert)"><strong>([^<]*)</strong>([^<]*)</div>"#).ok()
});
static FACT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"<dt>([^<]*)</dt><dd>([^<]*)</dd>").ok());
static REFERENCE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"<td><code>([^<]*)</code></td><td>([0-9]+)</td>").ok());
static CSRF: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"name="csrf" value="([0-9a-f]+)""#).ok());
static WRAPPED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"export BAO_WRAPPING_TOKEN=([A-Za-z0-9._-]+)").ok());
static SNIPPET: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?s)<h3>([^<]*)</h3><pre><code>(.*?)</code></pre>").ok());
static LAUNCH: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"http://127\.0\.0\.1:[0-9]+/\?k=[0-9a-f]+").ok());

fn unescape(text: &str) -> String {
    text.replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn setup(t: &mut Ctx) -> Result<()> {
    t.echo_server()?;
    t.quiet(&t.admin(&["auth", "enable", "userpass"]))?;
    t.quiet(&t.admin(&["auth", "enable", "approle"]))?;
    t.quiet(
        &t.admin(&["policy", "write", "project-admin", "-"])
            .stdin(ADMIN_POLICY),
    )?;
    t.quiet(&t.admin(&[
        "write",
        "auth/userpass/users/ana",
        &format!("password={PASSWORD}"),
        "policies=project-admin",
    ]))?;
    t.quiet(&t.admin(&[
        "write",
        "auth/approle/role/deploy-bot",
        "token_policies=project-admin",
    ]))?;
    // Started with no BAO_ADDR of the vault: its default is the address a
    // persistent vault has, and the person types the real one in the form.
    // The configuration a session shows must carry the one typed.
    let console = Cmd::new(
        "keyholder-mcp",
        &["console", "--port", &PORT.to_string(), "--no-browser"],
    )
    .env("BAO_ADDR", "https://127.0.0.1:8200");
    t.spawn(&console, "console.log")?;
    t.wait_for("the console", "console.log", |ctx| {
        std::fs::read_to_string(ctx.work().join("console.log"))
            .is_ok_and(|log| log.contains("/?k="))
    })?;
    Ok(())
}

/// The browser: curl with a cookie jar of this run.
fn curl(t: &Ctx, args: &[&str]) -> Cmd {
    let jar = t.work().join("cookies").to_string_lossy().into_owned();
    let mut all = vec!["-sS", "-b", &jar, "-c", &jar];
    all.extend(args);
    Cmd::new("curl", &all)
}

/// Gets the page and keeps it, for the search at the end.
fn page(t: &Ctx) -> Result<String> {
    let html = t.quiet(&curl(t, &[&format!("http://127.0.0.1:{PORT}/")]))?;
    let pages = t.work().join("pages.html");
    let mut all = std::fs::read_to_string(&pages).unwrap_or_default();
    all.push_str(&html);
    std::fs::write(pages, all)?;
    Ok(html)
}

fn csrf(html: &str) -> String {
    CSRF.as_ref()
        .and_then(|re| re.captures(html))
        .map(|c| c[1].to_owned())
        .unwrap_or_default()
}

/// Fills in a form the way a person does, and records what the person typed
/// (secrets by their name) and the message the next page shows.
fn submit(t: &mut Ctx, display: &str, action: &str, fields: &[(&str, &str)]) -> Result<()> {
    let token = csrf(&page(t)?);
    let mut args: Vec<String> = vec![
        "-o".into(),
        "/dev/null".into(),
        "--data-urlencode".into(),
        format!("csrf={token}"),
    ];
    for (name, value) in fields {
        args.push("--data-urlencode".into());
        args.push(format!("{name}={value}"));
    }
    args.push(format!("http://127.0.0.1:{PORT}{action}"));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    t.quiet(&curl(t, &args))?;
    let html = page(t)?;
    let message = NOTICE
        .as_ref()
        .and_then(|re| re.captures(&html))
        .map(|c| format!("{}: {}", &c[1], unescape(&c[2])))
        .unwrap_or_else(|| "(no message)".into());
    t.note(&format!("browser> {display}\npage>    {message}"))
}

/// The facts the page shows about where the person is.
fn facts(t: &mut Ctx) -> Result<()> {
    let html = page(t)?;
    let lines: Vec<String> = FACT
        .as_ref()
        .map(|re| {
            re.captures_iter(&html)
                .map(|c| format!("  {:<14}{}", &c[1], unescape(&c[2])))
                .collect()
        })
        .unwrap_or_default();
    t.note(&format!("page> Where you are\n{}", lines.join("\n")))
}

/// The table of the project's secrets.
fn references(t: &mut Ctx) -> Result<()> {
    let html = page(t)?;
    let lines: Vec<String> = REFERENCE
        .as_ref()
        .map(|re| {
            re.captures_iter(&html)
                .map(|c| format!("  {}  version {}", unescape(&c[1]), &c[2]))
                .collect()
        })
        .unwrap_or_default();
    let body = if lines.is_empty() {
        "  Nothing stored yet.".to_owned()
    } else {
        lines.join("\n")
    };
    t.note(&format!("page> Secrets of the project\n{body}"))
}

fn sign_in(t: &mut Ctx) -> Result<()> {
    t.step("Open the console and sign in with a user and password")?;
    let log = std::fs::read_to_string(t.work().join("console.log"))?;
    let launch = LAUNCH
        .as_ref()
        .and_then(|re| re.find(&log))
        .map(|m| m.as_str().to_owned())
        .ok_or("the console printed no address")?;
    t.note("keyholder-mcp console prints the address to open; its key is exchanged for a cookie of this browser.")?;
    t.note("$ keyholder-mcp console\nKeyholder console: http://127.0.0.1:18300/?k=<key>\nOpen it in your browser. Ctrl-C stops the console and signs you out.")?;
    t.quiet(&curl(t, &["-o", "/dev/null", &launch]))?;
    let refused = t.run(&Cmd::new(
        "curl",
        &[
            "-s",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            &format!("http://127.0.0.1:{PORT}/"),
        ],
    ))?;
    t.note(&format!(
        "Another browser, without the cookie, gets HTTP {}.",
        refused.stdout
    ))?;
    submit(
        t,
        "User and password: user ana, password <a wrong one>",
        "/signin",
        &[
            ("method", "userpass"),
            ("username", "ana"),
            ("password", "pw-fake-wrong"),
            ("auth_mount", "userpass"),
            ("addr", "http://127.0.0.1:18200"),
            ("project", "my-project"),
            ("kv_mount", "secret"),
        ],
    )?;
    submit(
        t,
        "User and password: user ana, password <ana's password>",
        "/signin",
        &[
            ("method", "userpass"),
            ("username", "ana"),
            ("password", PASSWORD),
            ("auth_mount", "userpass"),
            ("addr", "http://127.0.0.1:18200"),
            ("project", "my-project"),
            ("kv_mount", "secret"),
        ],
    )?;
    facts(t)
}

fn secrets(t: &mut Ctx) -> Result<()> {
    t.step("Keep values in the project, by name")?;
    references(t)?;
    submit(
        t,
        "Keep a value: where dev, name API_TOKEN, value <the API token>",
        "/secrets/put",
        &[("path", "dev"), ("key", "API_TOKEN"), ("value", STORED)],
    )?;
    submit(
        t,
        "Keep a value: where prod/db, name PASSWORD, value <the database password>",
        "/secrets/put",
        &[("path", "prod/db"), ("key", "PASSWORD"), ("value", SECOND)],
    )?;
    references(t)?;
    submit(
        t,
        "Remove vault://my-project/prod/db/PASSWORD",
        "/secrets/remove",
        &[("path", "my-project/prod/db"), ("key", "PASSWORD")],
    )?;
    references(t)?;
    t.note("The vault has what the console kept:")?;
    t.show_admin(&[
        "kv",
        "get",
        "-mount=secret",
        "-field=API_TOKEN",
        "my-project/dev",
    ])
}

fn session(t: &mut Ctx) -> Result<()> {
    t.step("Issue a session and start the agent with it")?;
    submit(
        t,
        "Issue the session: policy my-project-read, lasts 1h, commands curl",
        "/session",
        &[
            ("policy", "my-project-read"),
            ("extra", ""),
            ("ttl", "1h"),
            ("allow", "curl"),
        ],
    )?;
    // The page with the token was read by `submit`; it is shown only once.
    let pages = std::fs::read_to_string(t.work().join("pages.html"))?;
    let wrapped = WRAPPED
        .as_ref()
        .and_then(|re| re.captures_iter(&pages).last())
        .map(|c| c[1].to_owned())
        .ok_or("the console showed no session token")?;
    // What the person copies from the page: the first two blocks, with
    // the token by its name.
    let html = pages
        .rsplit("<!doctype html>")
        .find(|page| page.contains("export BAO_WRAPPING_TOKEN="))
        .unwrap_or_default();
    let blocks: Vec<String> = SNIPPET
        .as_ref()
        .map(|re| {
            re.captures_iter(html)
                .take(2)
                .map(|c| {
                    format!(
                        "  {}\n{}",
                        unescape(&c[1]),
                        unescape(&c[2]).replace(&wrapped, "<wrapped token>")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    t.note(&format!(
        "page> Your session is ready\n{}",
        blocks.join("\n")
    ))?;
    t.note("The address is the one typed at sign-in, not the console's default. The person signs out of the console before starting the agent: the session token does not depend on the console's.")?;
    submit(t, "Sign out", "/signout", &[])?;
    t.show_admin(&["policy", "read", "my-project-read"])?;
    t.show_as(
        "BAO_WRAPPING_TOKEN=<from the console> khcall keyholder_list keyholder_run '{\"command\":\"curl\",\"args\":[\"-sS\",\"-H\",\"Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}\",\"http://127.0.0.1:18080/\"]}'",
        &Ctx::khcall(
            &wrapped,
            &[
                "keyholder_list",
                "keyholder_run",
                r#"{"command":"curl","args":["-sS","-H","Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}","http://127.0.0.1:18080/"]}"#,
            ],
        ),
    )?;
    let saw = t.server_saw(&format!("Bearer {STORED}"));
    t.note(&format!(
        "Did the API receive the value typed into the console? {saw}"
    ))
}

fn other_logins(t: &mut Ctx) -> Result<()> {
    t.step("Sign in with AppRole and with a token")?;
    let role_id = t.quiet(&t.admin(&[
        "read",
        "-field=role_id",
        "auth/approle/role/deploy-bot/role-id",
    ]))?;
    let secret_id = t.quiet(&t.admin(&[
        "write",
        "-f",
        "-field=secret_id",
        "auth/approle/role/deploy-bot/secret-id",
    ]))?;
    submit(
        t,
        "AppRole: role id <deploy-bot's>, secret id <a new one>",
        "/signin",
        &[
            ("method", "approle"),
            ("role_id", &role_id),
            ("secret_id", &secret_id),
            ("auth_mount", "approle"),
            ("addr", "http://127.0.0.1:18200"),
            ("project", "my-project"),
            ("kv_mount", "secret"),
        ],
    )?;
    facts(t)?;
    submit(t, "Sign out", "/signout", &[])?;
    let root = t.root_token.clone();
    submit(
        t,
        "Token: <the administrator's token>",
        "/signin",
        &[
            ("method", "token"),
            ("token", &root),
            ("addr", "http://127.0.0.1:18200"),
            ("project", "my-project"),
            ("kv_mount", "secret"),
        ],
    )?;
    facts(t)?;
    submit(t, "Sign out", "/signout", &[])?;

    // Every page the console served in this tutorial, searched for what was
    // typed into it.
    let pages = std::fs::read_to_string(t.work().join("pages.html"))?;
    let shown: Vec<&str> = [PASSWORD, STORED, SECOND, secret_id.as_str()]
        .into_iter()
        .filter(|value| pages.contains(value))
        .collect();
    t.note(&format!(
        "Did any page show a password, a secret id or a value typed into it? {}",
        if shown.is_empty() { "no" } else { "yes" }
    ))
}
