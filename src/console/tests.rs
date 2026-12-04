//! The console's doors: what a request needs before any page or form does
//! anything. What the forms do in a real vault is shown by the console
//! tutorial, against OpenBao.

use super::*;

/// A console on a free port, and a client that neither follows redirects
/// nor keeps cookies, so each test says exactly what it sends.
async fn start() -> (Arc<Console>, String, reqwest::Client) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    // Nothing listens at this address: a sign-in fails at once.
    let base = bao::Config {
        addr: "http://127.0.0.1:9".into(),
        timeout: Duration::from_secs(2),
        ..Default::default()
    };
    let console = Arc::new(
        Console::new(
            port,
            base,
            "my-project".into(),
            "secret".into(),
            "curl".into(),
        )
        .unwrap(),
    );
    tokio::spawn(axum::serve(listener, app(Arc::clone(&console))).into_future());
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .unwrap();
    (console, format!("http://127.0.0.1:{port}"), client)
}

fn cookie_of(c: &Console) -> String {
    format!("{COOKIE}={}", c.cookie)
}

#[tokio::test]
async fn the_launch_key_is_exchanged_for_a_cookie() {
    let (c, url, client) = start().await;
    let r = client
        .get(format!("{url}/?k={}", c.launch))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let set = r.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set.starts_with(&cookie_of(&c)), "{set}");
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Strict"),
        "{set}"
    );

    // With the cookie, the sign-in page; it carries the guards of every answer.
    let r = client
        .get(format!("{url}/"))
        .header(header::COOKIE, cookie_of(&c))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
    assert!(
        r.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .starts_with("default-src 'self'")
    );
    let html = r.text().await.unwrap();
    assert!(html.contains("<html lang=\"en\">"));
    assert!(html.contains("<label for=\"token\">"));
}

#[tokio::test]
async fn without_the_key_or_the_cookie_nothing_opens() {
    let (_, url, client) = start().await;
    for path in ["/", "/?k=wrong", "/?method=userpass"] {
        let r = client.get(format!("{url}{path}")).send().await.unwrap();
        assert_eq!(r.status(), 403, "{path}");
    }
}

#[tokio::test]
async fn another_host_name_is_refused() {
    // A site whose name resolves to 127.0.0.1 still sends its own name.
    let (c, url, client) = start().await;
    let r = client
        .get(format!("{url}/?k={}", c.launch))
        .header(header::HOST, "attacker.example:80")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
}

#[tokio::test]
async fn a_form_needs_the_cookie_the_token_and_this_origin() {
    let (c, url, client) = start().await;
    let post = |cookie: Option<String>, csrf: &str, origin: Option<&str>| {
        let mut req = client
            .post(format!("{url}/signin"))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(format!("csrf={csrf}&method=token&token=x&project=p"));
        if let Some(cookie) = cookie {
            req = req.header(header::COOKIE, cookie);
        }
        if let Some(origin) = origin {
            req = req.header(header::ORIGIN, origin);
        }
        req.send()
    };
    let good = c.csrf.clone();
    assert_eq!(post(None, &good, None).await.unwrap().status(), 403);
    assert_eq!(
        post(Some(cookie_of(&c)), "nope", None)
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        post(
            Some(cookie_of(&c)),
            &good,
            Some("https://elsewhere.example")
        )
        .await
        .unwrap()
        .status(),
        403
    );
    // All three right: the form is taken, and the vault (unreachable here)
    // is what fails.
    let r = post(Some(cookie_of(&c)), &good, Some(&url)).await.unwrap();
    assert_eq!(r.status(), 303);
    let notice = c.notice.lock().await.clone().unwrap();
    assert!(!notice.ok);
    assert!(
        notice.text.contains("cannot reach the vault"),
        "{}",
        notice.text
    );
    assert!(!notice.text.contains("token=x"));
}

#[tokio::test]
async fn the_page_speaks_portuguese_when_asked() {
    let (c, url, client) = start().await;
    let r = client.get(format!("{url}/?lang=pt")).send().await.unwrap();
    assert_eq!(r.status(), 303);
    let html = client
        .get(format!("{url}/"))
        .header(
            header::COOKIE,
            format!("{}; {LANG_COOKIE}=pt", cookie_of(&c)),
        )
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("<html lang=\"pt-BR\">"));
    assert!(html.contains("Entrar no cofre"));
}

#[test]
fn paths_are_made_inside_the_project() {
    assert_eq!(in_project("my-project", "dev"), "my-project/dev");
    assert_eq!(in_project("my-project", "/prod/db/"), "my-project/prod/db");
    assert_eq!(in_project("my-project", ""), "my-project");
    assert_eq!(in_project("", "dev"), "dev");
}

#[test]
fn comparison_is_exact() {
    assert!(same("abc", "abc"));
    assert!(!same("abc", "abd"));
    assert!(!same("abc", "abcd"));
}
