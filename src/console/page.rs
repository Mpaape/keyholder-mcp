//! The pages of the console: plain HTML forms rendered on the server, no
//! script. Every field has a label, every message is announced, and the
//! pages work with a keyboard and a screen reader as browsers make forms
//! work. English and Brazilian Portuguese.

use std::fmt::Write as _;

/// The language of the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pt => "pt-BR",
        }
    }

    /// Picks the text of this language.
    pub fn t(self, en: &'static str, pt: &'static str) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Pt => pt,
        }
    }

    /// From a cookie value or an Accept-Language header.
    pub fn from_header(text: &str) -> Self {
        let first = text.split(',').next().unwrap_or_default().trim();
        if first.to_ascii_lowercase().starts_with("pt") {
            Lang::Pt
        } else {
            Lang::En
        }
    }
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A message shown at the top of the next page.
#[derive(Debug, Clone)]
pub struct Notice {
    pub ok: bool,
    pub text: String,
}

const MARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><rect x="6" y="6" width="52" height="52" rx="14"/><circle cx="32" cy="27" r="8"/><path d="M28.5 33 L26 46 L38 46 L35.5 33"/></svg>"#;

pub const FAVICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="2" y="2" width="60" height="60" rx="14" fill="#111111"/><circle cx="32" cy="26" r="9" fill="#ffffff"/><path d="M28 32 L25 48 L39 48 L36 32 Z" fill="#ffffff"/></svg>"##;

/// Black and white, lines, a visible focus ring; light and dark.
pub const CSS: &str = r#":root{--ink:#111111;--ground:#ffffff;--hair:#d4d4d8;--muted:#5f5f66;--wash:#f4f4f5;--bad:#a1121a;--good:#11602a;
--sans:ui-sans-serif,system-ui,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;--mono:ui-monospace,"SF Mono",Menlo,Consolas,"Liberation Mono",monospace}
@media (prefers-color-scheme:dark){:root{--ink:#f4f4f5;--ground:#111111;--hair:#3a3a40;--muted:#a8a8b0;--wash:#1c1c1f;--bad:#ff8a8f;--good:#7ee2a0}}
*{box-sizing:border-box}
body{margin:0;background:var(--ground);color:var(--ink);font:16px/1.6 var(--sans)}
a{color:inherit;text-underline-offset:3px}
.skip{position:absolute;left:-9999px}.skip:focus{left:16px;top:8px;background:var(--ground);padding:8px;border:2px solid var(--ink)}
header.top{display:flex;align-items:center;gap:12px;padding:12px 20px;border-bottom:1px solid var(--hair);flex-wrap:wrap}
header.top svg{width:28px;height:28px;stroke:var(--ink)}
header.top .name{font-weight:700;font-size:18px}
header.top nav{margin-left:auto;display:flex;gap:16px;align-items:center}
main{max-width:880px;margin:0 auto;padding:24px 16px 64px}
h1{font-size:28px;line-height:1.2;margin:8px 0 16px}
h2{font-size:20px;margin:40px 0 8px;padding-top:16px;border-top:1px solid var(--hair)}
p.hint,.hint{color:var(--muted);font-size:14px;margin:4px 0 12px}
form{margin:12px 0}
fieldset{border:1px solid var(--hair);border-radius:6px;padding:12px 16px;margin:12px 0}
legend{font-weight:600;padding:0 6px}
.field{display:flex;flex-direction:column;gap:4px;margin:10px 0}
label{font-weight:600;font-size:15px}
input,select{font:15px var(--mono);padding:8px 10px;border:1px solid var(--ink);border-radius:4px;background:var(--ground);color:var(--ink);max-width:100%}
input[type=password],input[type=text],input[type=url]{width:28rem}
button{font:600 15px var(--sans);padding:9px 16px;border:2px solid var(--ink);border-radius:4px;background:var(--ink);color:var(--ground);cursor:pointer}
button.quiet{background:transparent;color:var(--ink);border-width:1px;padding:4px 10px;font-size:14px}
:focus-visible{outline:3px solid var(--ink);outline-offset:2px}
.notice{border:2px solid var(--good);border-radius:6px;padding:10px 14px;margin:12px 0}
.notice.bad{border-color:var(--bad)}
.notice strong{display:block}
table{border-collapse:collapse;width:100%;margin:8px 0}
th,td{text-align:left;padding:8px 6px;border-bottom:1px solid var(--hair);vertical-align:top}
th{font-size:13px;text-transform:uppercase;letter-spacing:.06em;color:var(--muted)}
code,pre{font-family:var(--mono);font-size:14px}
pre{background:var(--wash);border:1px solid var(--hair);border-radius:6px;padding:12px;overflow-x:auto;white-space:pre-wrap;word-break:break-all}
.methods{display:flex;gap:8px;flex-wrap:wrap;padding:0;list-style:none;margin:8px 0}
.methods a{display:inline-block;padding:6px 12px;border:1px solid var(--ink);border-radius:999px;text-decoration:none}
.methods a[aria-current=page]{background:var(--ink);color:var(--ground)}
dl.facts{display:grid;grid-template-columns:max-content 1fr;gap:4px 16px;margin:8px 0}
dl.facts dt{color:var(--muted)}dl.facts dd{margin:0;font-family:var(--mono);font-size:14px;word-break:break-all}
@media (max-width:600px){input[type=password],input[type=text],input[type=url]{width:100%}dl.facts{grid-template-columns:1fr}}
"#;

/// The whole page around a body.
pub fn document(
    lang: Lang,
    title: &str,
    notice: Option<&Notice>,
    signed: bool,
    csrf: &str,
    body: &str,
) -> String {
    let other = match lang {
        Lang::En => ("/?lang=pt", "Português", "pt-BR"),
        Lang::Pt => ("/?lang=en", "English", "en"),
    };
    let notice = notice.map_or(String::new(), |n| {
        // A success is announced politely; a failure at once.
        let (class, role, head) = if n.ok {
            ("notice", "status", lang.t("Done", "Feito"))
        } else {
            ("notice bad", "alert", lang.t("Not done", "Não foi feito"))
        };
        format!(
            "<div class=\"{class}\" id=\"notice\" tabindex=\"-1\" role=\"{role}\"><strong>{head}</strong>{}</div>",
            escape(&n.text)
        )
    });
    let sign_out = if signed {
        format!(
            "<form method=\"post\" action=\"/signout\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><button class=\"quiet\" type=\"submit\">{}</button></form>",
            lang.t("Sign out", "Sair")
        )
    } else {
        String::new()
    };
    format!(
        "<!doctype html>\n<html lang=\"{code}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title} · Keyholder</title>\n<link rel=\"icon\" href=\"/favicon.svg\" type=\"image/svg+xml\">\n\
         <link rel=\"stylesheet\" href=\"/console.css\">\n</head>\n<body>\n\
         <a class=\"skip\" href=\"#main\">{skip}</a>\n\
         <header class=\"top\">{MARK}<span class=\"name\">Keyholder</span><span class=\"hint\">{console}</span>\
         <nav aria-label=\"{nav}\"><a href=\"{href}\" hreflang=\"{hreflang}\" lang=\"{hreflang}\">{label}</a>{sign_out}</nav></header>\n\
         <main id=\"main\">\n<h1>{title}</h1>\n{notice}\n{body}\n</main>\n</body>\n</html>\n",
        code = lang.code(),
        title = escape(title),
        skip = lang.t("Skip to the content", "Pular para o conteúdo"),
        console = lang.t("local console", "console local"),
        nav = lang.t("Console", "Console"),
        href = other.0,
        label = other.1,
        hreflang = other.2,
    )
}

/// A labelled input, with its hint tied to it for screen readers.
pub fn field(id: &str, label: &str, kind: &str, value: &str, hint: &str, required: bool) -> String {
    let described = if hint.is_empty() {
        String::new()
    } else {
        format!(" aria-describedby=\"{id}-hint\"")
    };
    let hint = if hint.is_empty() {
        String::new()
    } else {
        format!(
            "<span class=\"hint\" id=\"{id}-hint\">{}</span>",
            escape(hint)
        )
    };
    let required = if required { " required" } else { "" };
    let extra = if kind == "password" {
        " autocomplete=\"off\" spellcheck=\"false\""
    } else {
        " spellcheck=\"false\""
    };
    format!(
        "<div class=\"field\"><label for=\"{id}\">{}</label>{hint}<input id=\"{id}\" name=\"{id}\" type=\"{kind}\" value=\"{}\"{described}{required}{extra}></div>",
        escape(label),
        escape(value),
    )
}

/// The hidden field every form carries, checked on every POST.
pub fn csrf_field(csrf: &str) -> String {
    format!("<input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">")
}

/// A ready-to-copy block, with what it is for.
pub fn snippet(out: &mut String, title: &str, text: &str) {
    let _ = write!(
        out,
        "<h3>{}</h3><pre><code>{}</code></pre>",
        escape(title),
        escape(text)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_what_html_reads_as_markup() {
        assert_eq!(
            escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }

    #[test]
    fn a_field_is_labelled_and_described() {
        let html = field("token", "Token", "password", "", "Never shown again.", true);
        assert!(html.contains("<label for=\"token\">Token</label>"));
        assert!(html.contains("aria-describedby=\"token-hint\""));
        assert!(html.contains("id=\"token-hint\""));
        assert!(html.contains(" required"));
    }

    #[test]
    fn the_language_follows_the_browser() {
        assert_eq!(Lang::from_header("pt-BR,pt;q=0.9,en;q=0.8"), Lang::Pt);
        assert_eq!(Lang::from_header("en-US,en"), Lang::En);
        assert_eq!(Lang::from_header(""), Lang::En);
    }
}
