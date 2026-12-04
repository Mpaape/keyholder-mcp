//! kh-site builds the documentation site: the pages of `docs/` in English
//! and Brazilian Portuguese, with the recorded tutorial transcripts placed
//! where the pages include them.
//!
//! ```text
//! kh-site build [directory]     default: site
//! ```
//!
//! The build fails, and says where, when a page of the navigation is
//! missing in either language, an included transcript does not exist, or a
//! link between pages points at a page or a heading that is not there. So
//! what is published cannot refer to something that does not exist.

mod nav;
mod promo;
mod style;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use nav::{Lang, Page, SECTIONS, pages};

type Result<T> = std::result::Result<T, String>;

pub const REPOSITORY: &str = "https://github.com/Mpaape/keyholder-mcp";
/// Where the site is published: for addresses that must be complete.
pub const SITE: &str = "https://mpaape.github.io/keyholder-mcp/";
const QUICKSTART: &str = "demo/tutorials/quickstart/expected";

/// Compiles a pattern written in this tool. Each one is a constant that the
/// build exercises, so whether it compiles cannot depend on any input.
#[allow(clippy::expect_used)]
fn pattern(re: &str) -> Regex {
    Regex::new(re).expect("a constant pattern of this tool")
}

static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)<h([1-6])>(.*?)</h[1-6]>"));
static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"<[^>]+>"));
static HREF: LazyLock<Regex> = LazyLock::new(|| pattern(r#"href="([^"]*)""#));
static INCLUDE: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)^--8<-- "([^"]+)"[ \t]*$"#));

/// A link from one page to a page of the site, kept to be checked once
/// every page is known.
struct Link {
    /// As written in the source, for the error message.
    written: String,
    /// The site address of the page it points at.
    target: String,
    anchor: Option<String>,
}

/// One page, ready to be written.
struct Rendered {
    lang: Lang,
    page: &'static Page,
    title: String,
    body: String,
    ids: BTreeSet<String>,
    links: Vec<Link>,
    mermaid: bool,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = match args.as_slice() {
        ["build"] => "site",
        ["build", dir] => dir,
        _ => {
            eprintln!("usage: kh-site build [directory]");
            return ExitCode::from(2);
        }
    };
    match repository_root().and_then(|root| build(&root, &root.join(out))) {
        Ok(count) => {
            println!("site: {count} pages written to {out}/");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            eprintln!("kh-site: {problems}");
            ExitCode::FAILURE
        }
    }
}

/// The directory that holds `docs/`, found from the current one.
fn repository_root() -> Result<PathBuf> {
    let start = std::env::current_dir().map_err(|e| e.to_string())?;
    start
        .ancestors()
        .find(|dir| dir.join("docs").is_dir() && dir.join("Cargo.toml").is_file())
        .map(Path::to_owned)
        .ok_or_else(|| "run kh-site inside the keyholder-mcp repository".to_owned())
}

/// Renders every page, checks every link, then writes the site. Returns how
/// many pages were written, or every problem found.
fn build(root: &Path, out: &Path) -> Result<usize> {
    let version = crate_version(root)?;
    let mut rendered = Vec::new();
    let mut problems = Vec::new();
    for lang in Lang::ALL {
        for page in pages() {
            match render(root, lang, page, &version) {
                Ok(done) => rendered.push(done),
                Err(e) => problems.push(format!("docs/{}{}: {e}", lang.prefix(), page.path)),
            }
        }
    }
    let ids: BTreeMap<String, &BTreeSet<String>> = rendered
        .iter()
        .map(|r| (r.page.url(r.lang), &r.ids))
        .collect();
    for r in &rendered {
        for link in &r.links {
            let here = format!("docs/{}{}", r.lang.prefix(), r.page.path);
            match (ids.get(&link.target), &link.anchor) {
                (None, _) => problems.push(format!(
                    "{here}: link to a page that is not in the site: {}",
                    link.written
                )),
                (Some(known), Some(anchor)) if !known.contains(anchor) => {
                    problems.push(format!(
                        "{here}: no heading for the anchor in {}",
                        link.written
                    ));
                }
                _ => {}
            }
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "{} problem(s)\n  {}",
            problems.len(),
            problems.join("\n  ")
        ));
    }

    let write = |path: PathBuf, text: &str| -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    if out.is_dir() {
        std::fs::remove_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    for r in &rendered {
        write(
            out.join(r.page.url(r.lang)).join("index.html"),
            &document(r, &version),
        )?;
    }
    write(out.join("assets/site.css"), style::CSS)?;
    write(out.join("assets/favicon.svg"), style::FAVICON)?;
    // What the project is shown with elsewhere, drawn from the same record.
    let recorded = Recorded::read(root)?;
    write(out.join("assets/demo.svg"), &promo::terminal(&recorded))?;
    let card = promo::card(&recorded);
    write(out.join("assets/card.svg"), &card)?;
    let png = promo::png(&card)?;
    std::fs::write(out.join("assets/card.png"), png)
        .map_err(|e| format!("assets/card.png: {e}"))?;
    for lang in Lang::ALL {
        write(
            out.join(lang.prefix()).join("deck/index.html"),
            &promo::deck(&recorded, lang, &version),
        )?;
    }
    // Tells GitHub Pages to publish the files as they are.
    write(out.join(".nojekyll"), "")?;
    Ok(rendered.len())
}

/// The version of the crate, from the workspace's `Cargo.toml`.
fn crate_version(root: &Path) -> Result<String> {
    let manifest =
        std::fs::read_to_string(root.join("Cargo.toml")).map_err(|e| format!("Cargo.toml: {e}"))?;
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or_else(|| "Cargo.toml has no version".to_owned())
}

fn render(root: &Path, lang: Lang, page: &'static Page, version: &str) -> Result<Rendered> {
    let path = root.join("docs").join(lang.prefix()).join(page.path);
    let source = std::fs::read_to_string(&path).map_err(|e| format!("cannot read it: {e}"))?;
    let mut source = include_transcripts(&source, root)?;
    if source.contains(DEMO_MARK) {
        source = source.replace(DEMO_MARK, &demo(root, lang)?);
    }
    let source = source.replace(VERSION_MARK, version);

    let mut options = comrak::Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    options.extension.alerts = true;
    // The pages are the project's own: their HTML is kept as written.
    options.render.r#unsafe = true;
    let html = comrak::markdown_to_html(&source, &options);

    let mermaid = html.contains("<pre><code class=\"language-mermaid\">");
    let html = html
        .replace(
            "<pre><code class=\"language-mermaid\">",
            "<pre class=\"mermaid\">",
        )
        .replace("<table>", "<div class=\"table\"><table>")
        .replace("</table>", "</table></div>");
    let html = if mermaid { close_diagrams(&html) } else { html };
    let (html, ids, title) = number_headings(&html);
    let (body, links) = resolve_links(&html, lang, page)?;
    Ok(Rendered {
        lang,
        page,
        title: title.unwrap_or_else(|| page.title(lang).to_owned()),
        body,
        ids,
        links,
        mermaid,
    })
}

/// A diagram is drawn from the text of its block: the block ends where the
/// code block ended.
fn close_diagrams(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<pre class=\"mermaid\">") {
        let (before, diagram) = rest.split_at(start);
        out.push_str(before);
        match diagram.find("</code></pre>") {
            Some(end) => {
                out.push_str(&diagram[..end]);
                out.push_str("</pre>");
                rest = &diagram[end + "</code></pre>".len()..];
            }
            None => {
                out.push_str(diagram);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Replaces each `--8<-- "path"` line by the file at that path of the
/// repository: a transcript recorded by a tutorial run.
fn include_transcripts(source: &str, root: &Path) -> Result<String> {
    let mut missing = Vec::new();
    let text =
        INCLUDE.replace_all(
            source,
            |caps: &regex::Captures<'_>| match std::fs::read_to_string(root.join(&caps[1])) {
                Ok(content) => content.trim_end_matches('\n').to_owned(),
                Err(_) => {
                    missing.push(caps[1].to_owned());
                    String::new()
                }
            },
        );
    if missing.is_empty() {
        Ok(text.into_owned())
    } else {
        Err(format!("included file not found: {}", missing.join(", ")))
    }
}

/// The text of a heading as the address of that heading: letters without
/// their accents, in lower case, words joined by hyphens.
fn slug(text: &str) -> String {
    let plain: String = text
        .nfkd()
        .filter(char::is_ascii)
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-') || c.is_whitespace())
        .collect();
    let mut out = String::new();
    for word in plain
        .trim()
        .to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|word| !word.is_empty())
    {
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(word);
    }
    out
}

/// The text inside some HTML: tags removed, entities back to characters.
fn text_of(html: &str) -> String {
    TAG.replace_all(html, "")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Gives every heading an id and a link to itself. Returns the HTML, the
/// ids, and the text of the first heading, which is the page's title.
fn number_headings(html: &str) -> (String, BTreeSet<String>, Option<String>) {
    let mut ids = BTreeSet::new();
    let mut title = None;
    let out = HEADING.replace_all(html, |caps: &regex::Captures<'_>| {
        let (level, inner) = (&caps[1], &caps[2]);
        let text = text_of(inner);
        if title.is_none() {
            title = Some(text.trim().to_owned());
        }
        let base = slug(&text);
        let mut id = base.clone();
        let mut n = 0;
        while id.is_empty() || !ids.insert(id.clone()) {
            n += 1;
            id = format!("{base}_{n}");
        }
        format!("<h{level} id=\"{id}\">{inner}<a class=\"anchor\" href=\"#{id}\" aria-label=\"link to this section\">#</a></h{level}>")
    });
    (out.into_owned(), ids, title)
}

/// Turns links between source files into links between pages, and collects
/// them to be checked. Links to other sites are left as they are.
fn resolve_links(html: &str, lang: Lang, page: &Page) -> Result<(String, Vec<Link>)> {
    let here = page.url(lang);
    let source = format!("{}{}", lang.prefix(), page.path);
    let known: BTreeMap<String, String> = Lang::ALL
        .into_iter()
        .flat_map(|l| pages().map(move |p| (format!("{}{}", l.prefix(), p.path), p.url(l))))
        .collect();
    let mut links = Vec::new();
    let mut bad = Vec::new();
    let out = HREF.replace_all(html, |caps: &regex::Captures<'_>| {
        let written = &caps[1];
        if written.contains("://") || written.starts_with("mailto:") {
            return caps[0].to_owned();
        }
        let (path, anchor) = match written.split_once('#') {
            Some((path, anchor)) => (path, Some(anchor.to_owned())),
            None => (written, None),
        };
        let target = if path.is_empty() {
            Some(here.clone())
        } else {
            join(&source, path).and_then(|file| known.get(&file).cloned())
        };
        let Some(target) = target else {
            bad.push(written.to_owned());
            return caps[0].to_owned();
        };
        let mut href = relative(&here, &target);
        if let Some(anchor) = &anchor {
            href = format!("{href}#{anchor}");
        }
        links.push(Link {
            written: written.to_owned(),
            target,
            anchor,
        });
        format!("href=\"{href}\"")
    });
    if bad.is_empty() {
        Ok((out.into_owned(), links))
    } else {
        Err(format!(
            "link to something that is not a page of the site: {}",
            bad.join(", ")
        ))
    }
}

/// The file a relative link points at, from the file that has the link.
/// Both are relative to `docs/`. `None` when the link leaves `docs/`.
fn join(from: &str, link: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    let file = parts.join("/");
    // A link to a directory is a link to its index page.
    Some(if link.ends_with('/') || file.is_empty() {
        format!("{file}{}index.md", if file.is_empty() { "" } else { "/" })
    } else {
        file
    })
}

/// The address of one page of the site as seen from another.
fn relative(from: &str, to: &str) -> String {
    let parts = |url: &str| -> Vec<String> {
        url.split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (from, to) = (parts(from), parts(to));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out = "../".repeat(from.len() - common);
    for part in &to[common..] {
        out.push_str(part);
        out.push('/');
    }
    if out.is_empty() {
        out.push_str("./");
    }
    out
}

const DEMO_MARK: &str = "<!-- kh:demo -->";
const VERSION_MARK: &str = "<!-- kh:version -->";

/// What the recorded quickstart run shows: the header the agent wrote, the
/// token the vault held, and what the agent read back.
pub struct Recorded {
    pub header: String,
    pub token: String,
    pub read_back: String,
}

impl Recorded {
    /// Reads the three lines from the quickstart's recorded transcripts, and
    /// fails when the record does not confirm that the API got the token.
    pub fn read(root: &Path) -> Result<Self> {
        let read = |name: &str| {
            std::fs::read_to_string(root.join(QUICKSTART).join(name))
                .map_err(|e| format!("{QUICKSTART}/{name}: {e}"))
        };
        let (stored, run) = (read("01-store.txt")?, read("03-run.txt")?);
        let after = |text: &str, mark: &str| text.split_once(mark).map(|(_, rest)| rest.to_owned());
        let token = after(&stored, "API_TOKEN=")
            .and_then(|rest| rest.split_whitespace().next().map(str::to_owned))
            .ok_or("the quickstart record does not show the stored token")?;
        let header = after(&run, "\"-H\",\"")
            .and_then(|rest| rest.split_once('"').map(|(header, _)| header.to_owned()))
            .ok_or("the quickstart record does not show the request header")?;
        let read_back = after(&run, "\"stdout\": \"")
            .and_then(|rest| rest.split_once("\\n\"").map(|(line, _)| line.to_owned()))
            .ok_or("the quickstart record does not show what the agent read")?;
        if !run.contains("Did the API receive the stored token? yes") {
            return Err("the quickstart record does not confirm what the API received".into());
        }
        Ok(Self {
            header,
            token,
            read_back,
        })
    }

    /// The header as the API received it: the reference replaced by the
    /// value. Returns the part before the value and the value.
    pub fn received(&self) -> (&str, &str) {
        let before = self
            .header
            .split_once("{{")
            .map_or(self.header.as_str(), |(b, _)| b);
        (before, &self.token)
    }

    /// What the agent read, split around the label that stands for the
    /// value: before, label, after.
    pub fn masked(&self) -> (&str, &str, &str) {
        match (self.read_back.find("[hidden:"), self.read_back.find(']')) {
            (Some(start), Some(end)) if end > start => (
                &self.read_back[..start],
                &self.read_back[start..=end],
                &self.read_back[end + 1..],
            ),
            _ => (self.read_back.as_str(), "", ""),
        }
    }
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The words of the demonstration, in each language.
pub fn demo_words(lang: Lang) -> [&'static str; 4] {
    match lang {
        Lang::En => [
            "The agent asks keyholder_run",
            "The API receives",
            "The agent reads back",
            "A recorded run with a fake token, checked on every build:",
        ],
        Lang::Pt => [
            "O agente pede ao keyholder_run",
            "A API recebe",
            "O agente lê de volta",
            "Uma execução gravada, com token falso, conferida a cada build:",
        ],
    }
}

/// The three panes of the demonstration: one request, seen by the API and
/// by the agent. Every line comes from the recorded quickstart run.
pub fn demo_panes(recorded: &Recorded, lang: Lang) -> String {
    let [asks, receives, reads, _] = demo_words(lang);
    let (before, value) = recorded.received();
    let (start, label, end) = recorded.masked();
    format!(
        "<div class=\"demo\">\
         <div class=\"pane\"><p class=\"who\">{asks}</p><pre>curl -H \"{}\" …</pre></div>\
         <div class=\"pane\"><p class=\"who\">{receives}</p><pre>{}<span class=\"value\">{}</span></pre></div>\
         <div class=\"pane\"><p class=\"who\">{reads}</p><pre>{}<span class=\"hidden\">{}</span>{}</pre></div>\
         </div>",
        escape(&recorded.header),
        escape(before),
        escape(value),
        escape(start),
        escape(label),
        escape(end),
    )
}

/// The demonstration on the home page, with its caption.
fn demo(root: &Path, lang: Lang) -> Result<String> {
    let recorded = Recorded::read(root)?;
    let caption = demo_words(lang)[3];
    Ok(format!(
        "{}\n<p class=\"caption\">{caption} <a href=\"tutorials/quickstart.md\">quickstart</a>.</p>\n",
        demo_panes(&recorded, lang)
    ))
}

/// The whole HTML document of a page.
fn document(r: &Rendered, version: &str) -> String {
    let here = r.page.url(r.lang);
    let to = |url: &str| relative(&here, url);
    let home = to(r.lang.prefix());
    let assets = to("assets/");
    let other = r.lang.other();
    let other_url = to(&r.page.url(other));

    let mut nav = String::new();
    for section in SECTIONS {
        let _ = write!(nav, "<p>{}</p>", section.title(r.lang));
        for page in section.pages {
            let class = if page.path == r.page.path {
                " class=\"here\""
            } else {
                ""
            };
            let _ = write!(
                nav,
                "<a{class} href=\"{}\">{}</a>",
                to(&page.url(r.lang)),
                page.title(r.lang)
            );
        }
    }

    let order: Vec<&Page> = pages().collect();
    let position = order
        .iter()
        .position(|p| p.path == r.page.path)
        .unwrap_or(0);
    let (previous, next, menu) = match r.lang {
        Lang::En => ("Previous", "Next", "Menu"),
        Lang::Pt => ("Anterior", "Próxima", "Menu"),
    };
    let mut pager = String::from("<div class=\"pager\">");
    match position.checked_sub(1).and_then(|i| order.get(i)) {
        Some(page) => {
            let _ = write!(
                pager,
                "<a href=\"{}\"><span>{previous}</span>{}</a>",
                to(&page.url(r.lang)),
                page.title(r.lang)
            );
        }
        None => pager.push_str("<span></span>"),
    }
    if let Some(page) = order.get(position + 1) {
        let _ = write!(
            pager,
            "<a href=\"{}\" style=\"text-align:right\"><span>{next}</span>{}</a>",
            to(&page.url(r.lang)),
            page.title(r.lang)
        );
    }
    pager.push_str("</div>");

    let is_home = r.page.path == "index.md";
    let title = if is_home {
        "Keyholder MCP".to_owned()
    } else {
        format!("{} · Keyholder MCP", r.title)
    };
    let description = match r.lang {
        Lang::En => {
            "Let AI agents use your credentials without ever seeing them. An MCP server over OpenBao."
        }
        Lang::Pt => {
            "Deixe agentes de IA usarem suas credenciais sem nunca vê-las. Um servidor MCP sobre o OpenBao."
        }
    };
    // Diagrams are drawn in the browser from the text of their block.
    let diagrams = if r.mermaid {
        "<script type=\"module\">import mermaid from \"https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.esm.min.mjs\";mermaid.initialize({startOnLoad:true,theme:\"neutral\"});</script>"
    } else {
        ""
    };
    format!(
        "<!doctype html>\n<html lang=\"{code}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<meta name=\"description\" content=\"{description}\">\n\
         <link rel=\"icon\" href=\"{assets}favicon.svg\" type=\"image/svg+xml\">\n\
         <link rel=\"stylesheet\" href=\"{assets}site.css\">\n\
         <link rel=\"alternate\" hreflang=\"{other_code}\" href=\"{other_url}\">\n\
         <meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{description}\">\n\
         <meta property=\"og:image\" content=\"{SITE}assets/card.png\">\n<meta name=\"twitter:card\" content=\"summary_large_image\">\n</head>\n<body>\n\
         <header class=\"top\"><a class=\"brand\" href=\"{home}\">{mark}keyholder</a><span class=\"spacer\"></span>\
         <a class=\"plain\" href=\"{other_url}\" lang=\"{other_code}\">{other_name}</a>\
         <a class=\"plain\" href=\"{REPOSITORY}\">GitHub</a></header>\n\
         <div class=\"frame\">\n<nav class=\"side\"><details open><summary>{menu}</summary>{nav}</details></nav>\n\
         <main{main_class}>\n{body}{pager}\n</main>\n</div>\n\
         <footer>Keyholder MCP {version} · MIT · <a href=\"{REPOSITORY}\">{REPOSITORY}</a> · <a href=\"{slides_url}\">{slides}</a></footer>\n{diagrams}\n</body>\n</html>\n",
        code = r.lang.code(),
        slides = match r.lang {
            Lang::En => "slides",
            Lang::Pt => "apresentação",
        },
        slides_url = to(&format!("{}deck/", r.lang.prefix())),
        other_code = other.code(),
        other_name = other.name(),
        mark = style::MARK,
        main_class = if is_home { " class=\"home\"" } else { "" },
        body = r.body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_match_the_links_the_pages_already_use() {
        for (heading, want) in [
            ("Dynamic credentials", "dynamic-credentials"),
            ("Credenciais dinâmicas", "credenciais-dinamicas"),
            (
                "/kh: a secret handed over in the chat",
                "kh-a-secret-handed-over-in-the-chat",
            ),
            ("keyholder_run", "keyholder_run"),
            ("11. Roadmap", "11-roadmap"),
            ("  Spaces   and -- hyphens ", "spaces-and-hyphens"),
        ] {
            assert_eq!(slug(heading), want, "{heading}");
        }
    }

    #[test]
    fn headings_get_distinct_ids_and_the_first_is_the_title() {
        let (html, ids, title) = number_headings(
            "<h1>Title</h1>\n<h2>Run it</h2>\n<h2>Run it</h2>\n<h3><code>a_b</code> &amp; c</h3>",
        );
        assert_eq!(title.as_deref(), Some("Title"));
        assert_eq!(
            ids.into_iter().collect::<Vec<_>>(),
            ["a_b-c", "run-it", "run-it_1", "title"]
        );
        assert!(html.contains("<h2 id=\"run-it_1\">Run it<a class=\"anchor\" href=\"#run-it_1\""));
    }

    #[test]
    fn links_between_files_become_links_between_pages() {
        assert_eq!(
            join("tutorials/quickstart.md", "../configuration.md").as_deref(),
            Some("configuration.md")
        );
        assert_eq!(
            join("pt-BR/index.md", "tutorials/masking.md").as_deref(),
            Some("pt-BR/tutorials/masking.md")
        );
        assert_eq!(
            join("index.md", "tutorials/").as_deref(),
            Some("tutorials/index.md")
        );
        assert_eq!(join("index.md", "../README.md"), None);
        assert_eq!(
            relative("tutorials/quickstart/", "configuration/"),
            "../../configuration/"
        );
        assert_eq!(
            relative("", "tutorials/quickstart/"),
            "tutorials/quickstart/"
        );
        assert_eq!(relative("pt-BR/tutorials/", "pt-BR/tutorials/"), "./");
        assert_eq!(relative("pt-BR/security/", ""), "../../");
    }

    #[test]
    fn a_missing_transcript_fails_the_page() {
        let root = std::env::temp_dir();
        let source = "```text\n--8<-- \"no/such/file.txt\"\n```\n";
        assert!(
            include_transcripts(source, &root)
                .unwrap_err()
                .contains("no/such/file.txt")
        );
        assert_eq!(include_transcripts("plain\n", &root).unwrap(), "plain\n");
    }
}
