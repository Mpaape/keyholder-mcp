//! What the project is shown with outside its documentation: an animated
//! terminal for a README, a card for link previews, and a short deck of
//! slides. Each is drawn from the recorded quickstart run, so none of them
//! can show something the program does not do.

use std::fmt::Write as _;

use crate::nav::Lang;
use crate::{REPOSITORY, Recorded, SITE, demo_panes, escape, style};

type Result<T> = std::result::Result<T, String>;

const INK: &str = "#111111";
const GROUND: &str = "#ffffff";
const MUTED: &str = "#737377";
const WASH: &str = "#f4f4f5";
const HAIR: &str = "#e6e6e8";
const MONO: &str = "ui-monospace, 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', monospace";
const SANS: &str =
    "ui-sans-serif, system-ui, 'Segoe UI', Roboto, Helvetica, Arial, 'DejaVu Sans', sans-serif";

/// The mark, placed and sized, in the given colour.
fn mark(x: f32, y: f32, size: f32, colour: &str) -> String {
    let scale = size / 64.0;
    format!(
        "<g transform=\"translate({x} {y}) scale({scale})\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"3\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\
         <rect x=\"6\" y=\"6\" width=\"52\" height=\"52\" rx=\"14\"/><circle cx=\"32\" cy=\"27\" r=\"8\"/><path d=\"M28.5 33 L26 46 L38 46 L35.5 33\"/></g>"
    )
}

/// Breaks a line into pieces of at most `width` characters, at spaces
/// where it can.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let mut word = word;
        // A word longer than a line is cut where the line ends.
        while word.chars().count() > width {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let cut = word
                .char_indices()
                .nth(width)
                .map_or(word.len(), |(i, _)| i);
            lines.push(word[..cut].to_owned());
            word = &word[cut..];
        }
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// An animated terminal: the request, what the API received and what the
/// agent read back, appearing one after the other. Without animation (a
/// renderer that ignores it) the whole text shows.
pub fn terminal(recorded: &Recorded) -> String {
    const WIDTH: usize = 86;
    let (before, value) = recorded.received();
    let (start, label, end) = recorded.masked();
    let blocks: [(&str, Vec<String>); 3] = [
        (
            "the agent asks",
            wrap(
                &format!("keyholder_run  curl -H \"{}\" …", recorded.header),
                WIDTH,
            ),
        ),
        ("the API receives", wrap(&format!("{before}{value}"), WIDTH)),
        (
            "the agent reads back",
            wrap(&format!("{start}{label}{end}"), WIDTH),
        ),
    ];
    let mut body = String::new();
    let mut y = 62.0;
    for (index, (who, lines)) in blocks.iter().enumerate() {
        let delay = 0.4 + index as f32 * 1.3;
        let _ = write!(
            body,
            "<g class=\"step\" style=\"animation-delay:{delay}s\">"
        );
        let _ = write!(
            body,
            "<text x=\"24\" y=\"{y}\" class=\"who\">{}</text>",
            escape(&who.to_uppercase())
        );
        y += 20.0;
        for line in lines {
            let _ = write!(
                body,
                "<text x=\"24\" y=\"{y}\" class=\"line\">{}</text>",
                escape(line)
            );
            y += 19.0;
        }
        body.push_str("</g>");
        y += 14.0;
    }
    let height = y + 6.0;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 760 {height}\" width=\"760\" height=\"{height}\" role=\"img\" aria-label=\"One request: the API receives the token, the agent reads a label\">\
         <style>\
         .frame{{fill:{GROUND};stroke:{INK}}}.bar{{stroke:{HAIR}}}.dot{{fill:{HAIR}}}\
         .who{{font:600 10px {MONO};letter-spacing:1.4px;fill:{MUTED}}}\
         .line{{font:12.5px {MONO};fill:{INK}}}.title{{font:600 11px {MONO};fill:{MUTED}}}\
         .step{{animation:appear .5s both}}\
         @keyframes appear{{from{{opacity:0}}to{{opacity:1}}}}\
         @media (prefers-reduced-motion: reduce){{.step{{animation:none}}}}\
         @media (prefers-color-scheme: dark){{.frame{{fill:#111111;stroke:#f4f4f5}}.line{{fill:#f4f4f5}}.bar{{stroke:#2c2c30}}.dot{{fill:#2c2c30}}}}\
         </style>\
         <rect class=\"frame\" x=\"0.5\" y=\"0.5\" width=\"759\" height=\"{}\" rx=\"6\"/>\
         <line class=\"bar\" x1=\"0\" y1=\"32\" x2=\"760\" y2=\"32\"/>\
         <circle class=\"dot\" cx=\"20\" cy=\"16\" r=\"5\"/><circle class=\"dot\" cx=\"38\" cy=\"16\" r=\"5\"/><circle class=\"dot\" cx=\"56\" cy=\"16\" r=\"5\"/>\
         <text x=\"380\" y=\"20\" text-anchor=\"middle\" class=\"title\">keyholder-mcp · a recorded run</text>\
         {body}</svg>\n",
        height - 1.0
    )
}

/// The card shown when a link to the project is shared: 1280 by 640.
pub fn card(recorded: &Recorded) -> String {
    let (before, value) = recorded.received();
    let (start, label, _) = recorded.masked();
    // The read-back line is long: the label is what matters.
    let start = start.rsplit_once("header ").map_or(start, |(_, rest)| rest);
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1280 640\" width=\"1280\" height=\"640\">\
         <rect width=\"1280\" height=\"640\" fill=\"{GROUND}\"/>\
         {mark}\
         <text x=\"172\" y=\"128\" font-family=\"{SANS}\" font-size=\"46\" font-weight=\"700\" fill=\"{INK}\" letter-spacing=\"-1\">keyholder</text>\
         <text x=\"80\" y=\"258\" font-family=\"{SANS}\" font-size=\"58\" font-weight=\"700\" fill=\"{INK}\" letter-spacing=\"-1.5\">Your AI agent uses the credential.</text>\
         <text x=\"80\" y=\"330\" font-family=\"{SANS}\" font-size=\"58\" font-weight=\"700\" fill=\"{INK}\" letter-spacing=\"-1.5\">It never sees it.</text>\
         <line x1=\"80\" y1=\"386\" x2=\"1200\" y2=\"386\" stroke=\"{HAIR}\" stroke-width=\"2\"/>\
         <text x=\"80\" y=\"440\" font-family=\"{MONO}\" font-size=\"17\" font-weight=\"600\" fill=\"{MUTED}\" letter-spacing=\"2.4\">THE API RECEIVES</text>\
         <rect x=\"76\" y=\"456\" width=\"1128\" height=\"44\" rx=\"4\" fill=\"{WASH}\"/>\
         <text x=\"92\" y=\"486\" font-family=\"{MONO}\" font-size=\"24\" fill=\"{INK}\">{received}</text>\
         <text x=\"80\" y=\"546\" font-family=\"{MONO}\" font-size=\"17\" font-weight=\"600\" fill=\"{MUTED}\" letter-spacing=\"2.4\">THE AGENT READS BACK</text>\
         <rect x=\"76\" y=\"562\" width=\"1128\" height=\"44\" rx=\"4\" fill=\"{INK}\"/>\
         <text x=\"92\" y=\"592\" font-family=\"{MONO}\" font-size=\"24\" fill=\"{GROUND}\">{read}</text>\
         </svg>\n",
        mark = mark(72.0, 64.0, 88.0, INK),
        received = escape(&format!("{before}{value}")),
        read = escape(&format!("{start}{label}")),
    )
}

/// The card as a PNG, for the places that do not show an SVG.
pub fn png(svg: &str) -> Result<Vec<u8>> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_str(svg, &options).map_err(|e| format!("the card: {e}"))?;
    let size = tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or("the card: no room for the image")?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| format!("the card: {e}"))
}

/// One slide: a title and its content as HTML.
struct Slide {
    title: &'static str,
    body: String,
}

fn list(items: &[&str]) -> String {
    let mut html = String::from("<ul>");
    for item in items {
        let _ = write!(html, "<li>{item}</li>");
    }
    html.push_str("</ul>");
    html
}

fn table(head: [&str; 2], rows: &[[&str; 2]]) -> String {
    let mut html = format!("<table><tr><th>{}</th><th>{}</th></tr>", head[0], head[1]);
    for [left, right] in rows {
        let _ = write!(html, "<tr><td>{left}</td><td>{right}</td></tr>");
    }
    html.push_str("</table>");
    html
}

fn slides(recorded: &Recorded, lang: Lang, version: &str) -> Vec<Slide> {
    let demo = demo_panes(recorded, lang);
    match lang {
        Lang::En => vec![
            Slide {
                title: "Your AI agent uses the credential. It never sees it.",
                body: format!("<p class=\"lede\">Keyholder MCP: an MCP server over OpenBao, or over the password manager you already use. One binary, written in Rust, MIT licensed. Version {version}.</p>"),
            },
            Slide {
                title: "The problem",
                body: list(&[
                    "An agent needs API keys, passwords and tokens to do real work.",
                    "Pasted into the chat, a <code>.env</code> file or a command the model writes, a credential ends up in the transcript and in logs.",
                    "The other vault servers for agents have a tool that reads the secret for the model.",
                    "Keyholder has none: the model only ever holds names.",
                ]),
            },
            Slide {
                title: "One request, two readers",
                body: format!("{demo}<p class=\"caption\">A recorded run with a fake token, checked on every build.</p>"),
            },
            Slide {
                title: "How a run goes",
                body: "<ol><li>You store the secret, outside the chat.</li><li>You give the server a session with a lifetime.</li><li>The agent writes a reference such as <code>{{vault://my-project/dev/API_TOKEN}}</code>.</li><li>Keyholder fills in the value when the command runs, without a shell, and masks it in the output.</li><li>The session ends on its own.</li></ol>".to_owned(),
            },
            Slide {
                title: "Every way a program takes a credential",
                body: table(
                    ["The program takes it", "You write"],
                    &[
                        ["in an argument, a header or a variable", "a placeholder in <code>args</code> or <code>env</code>"],
                        ["from a file", "<code>files</code> and <code>{{file:NAME}}</code>"],
                        ["on standard input: sudo -S, su, docker login", "<code>stdin</code>"],
                        ["by asking: ssh, sudo -A, git", "<code>askpass</code>, or <code>prompts</code> on a terminal"],
                        ["as a private key: ssh, scp, git", "<code>ssh_keys</code>, an agent for that run"],
                        ["made for one run: cloud keys, codes, certificates", "<code>credentials</code>, <code>{{bao://…}}</code>"],
                        ["typed by you in the chat", "<code>/kh</code>, then <code>{{kh://id}}</code>"],
                    ],
                ),
            },
            Slide {
                title: "Where the secrets live",
                body: list(&[
                    "<strong>OpenBao or HashiCorp Vault</strong>: a token, AppRole, a user and password, JWT, Kubernetes or a certificate opens the session.",
                    "<strong>Your password manager</strong>: pass, 1Password, Bitwarden, a keychain, a cloud secret manager, with one line of configuration and no vault.",
                    "<strong>Made on request</strong>: cloud credentials, one-time codes and certificates that exist for one run and are revoked after it.",
                ]),
            },
            Slide {
                title: "What it does not do",
                body: list(&[
                    "Hide the value from the command it runs: that command needs it.",
                    "Catch every transformation: base64, hexadecimal and URL encoding are masked, a reversed value is not.",
                    "Hide a <code>/kh</code> line from the chat client itself.",
                    "Stop a hostile agent running as your own OS user.",
                ]),
            },
            Slide {
                title: "Every claim is a recorded run",
                body: format!(
                    "{}<p class=\"lede\"><a href=\"{SITE}\">{SITE}</a><br><a href=\"{REPOSITORY}\">{REPOSITORY}</a></p>",
                    list(&[
                        "The tutorials drive the real programs: curl, ssh, sudo, su, git, pass, the AWS CLI, OpenBao.",
                        "Their transcripts are checked on every change, on Linux, macOS and Windows where the program exists.",
                        "The documentation includes those transcripts, so it cannot drift from the code.",
                    ])
                ),
            },
        ],
        Lang::Pt => vec![
            Slide {
                title: "Seu agente de IA usa a credencial. E nunca a vê.",
                body: format!("<p class=\"lede\">Keyholder MCP: um servidor MCP sobre o OpenBao, ou sobre o gerenciador de senhas que você já usa. Um binário, escrito em Rust, licença MIT. Versão {version}.</p>"),
            },
            Slide {
                title: "O problema",
                body: list(&[
                    "Um agente precisa de chaves de API, senhas e tokens para fazer trabalho real.",
                    "Colada no chat, num <code>.env</code> ou num comando escrito pelo modelo, a credencial vai parar na conversa e nos logs.",
                    "Os outros servidores de cofre para agentes têm uma tool que lê o segredo para o modelo.",
                    "O Keyholder não tem nenhuma: o modelo só segura nomes.",
                ]),
            },
            Slide {
                title: "Um pedido, dois leitores",
                body: format!("{demo}<p class=\"caption\">Uma execução gravada, com token falso, conferida a cada build.</p>"),
            },
            Slide {
                title: "Como é uma execução",
                body: "<ol><li>Você guarda o segredo, fora do chat.</li><li>Você dá ao servidor uma sessão com validade.</li><li>O agente escreve uma referência como <code>{{vault://my-project/dev/API_TOKEN}}</code>.</li><li>O Keyholder coloca o valor na hora em que o comando roda, sem shell, e o mascara na saída.</li><li>A sessão acaba sozinha.</li></ol>".to_owned(),
            },
            Slide {
                title: "Todo jeito de um programa receber uma credencial",
                body: table(
                    ["O programa recebe", "Você escreve"],
                    &[
                        ["num argumento, cabeçalho ou variável", "um placeholder em <code>args</code> ou <code>env</code>"],
                        ["de um arquivo", "<code>files</code> e <code>{{file:NOME}}</code>"],
                        ["pela entrada padrão: sudo -S, su, docker login", "<code>stdin</code>"],
                        ["perguntando: ssh, sudo -A, git", "<code>askpass</code>, ou <code>prompts</code> num terminal"],
                        ["como chave privada: ssh, scp, git", "<code>ssh_keys</code>, um agente só para a execução"],
                        ["criada para uma execução: chaves de nuvem, códigos, certificados", "<code>credentials</code>, <code>{{bao://…}}</code>"],
                        ["digitada por você no chat", "<code>/kh</code>, depois <code>{{kh://id}}</code>"],
                    ],
                ),
            },
            Slide {
                title: "Onde os segredos ficam",
                body: list(&[
                    "<strong>OpenBao ou HashiCorp Vault</strong>: um token, AppRole, usuário e senha, JWT, Kubernetes ou certificado abre a sessão.",
                    "<strong>Seu gerenciador de senhas</strong>: pass, 1Password, Bitwarden, as chaves do sistema, um gerenciador de segredos de nuvem, com uma linha de configuração e sem cofre.",
                    "<strong>Criados na hora</strong>: credenciais de nuvem, códigos de uso único e certificados que existem por uma execução e são revogados depois.",
                ]),
            },
            Slide {
                title: "O que ele não faz",
                body: list(&[
                    "Esconder o valor do comando que ele roda: o comando precisa dele.",
                    "Pegar toda transformação: base64, hexadecimal e codificação de URL são mascarados, um valor invertido não.",
                    "Esconder uma linha <code>/kh</code> do próprio cliente de chat.",
                    "Parar um agente hostil rodando com o seu usuário do sistema.",
                ]),
            },
            Slide {
                title: "Cada afirmação é uma execução gravada",
                body: format!(
                    "{}<p class=\"lede\"><a href=\"{SITE}pt-BR/\">{SITE}pt-BR/</a><br><a href=\"{REPOSITORY}\">{REPOSITORY}</a></p>",
                    list(&[
                        "Os tutoriais rodam os programas de verdade: curl, ssh, sudo, su, git, pass, a AWS CLI, o OpenBao.",
                        "As transcrições são conferidas a cada mudança, no Linux, macOS e Windows onde o programa existe.",
                        "A documentação inclui essas transcrições, então não se afasta do código.",
                    ])
                ),
            },
        ],
    }
}

/// The deck: one page, one slide per screen, printable one slide per sheet.
pub fn deck(recorded: &Recorded, lang: Lang, version: &str) -> String {
    let slides = slides(recorded, lang, version);
    let (title, home, back) = match lang {
        Lang::En => ("Keyholder MCP in eight slides", "../", "documentation"),
        Lang::Pt => ("Keyholder MCP em oito slides", "../", "documentação"),
    };
    let assets = match lang {
        Lang::En => "../assets/",
        Lang::Pt => "../../assets/",
    };
    let total = slides.len();
    let mut body = String::new();
    for (index, slide) in slides.iter().enumerate() {
        let _ = writeln!(
            body,
            "<section class=\"slide\"><header>{mark}<span>keyholder</span><span class=\"count\">{} / {total}</span></header><h1>{}</h1>{}</section>",
            index + 1,
            slide.title,
            slide.body,
            mark = style::MARK,
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"{code}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n\
         <link rel=\"icon\" href=\"{assets}favicon.svg\" type=\"image/svg+xml\">\n\
         <link rel=\"stylesheet\" href=\"{assets}site.css\">\n<style>{DECK_CSS}</style>\n</head>\n<body class=\"deck\">\n\
         {body}<p class=\"back\"><a href=\"{home}\">{back}</a></p>\n</body>\n</html>\n",
        code = lang.code(),
    )
}

/// On screen each slide fills the window and the page snaps from one to
/// the next; on paper each slide is a landscape sheet.
const DECK_CSS: &str = "body.deck{scroll-snap-type:y mandatory;overflow-y:scroll;height:100vh}\
.slide{min-height:100vh;scroll-snap-align:start;padding:6vh 8vw;display:flex;flex-direction:column;justify-content:center;border-bottom:1px solid var(--hair)}\
.slide header{display:flex;align-items:center;gap:10px;font-weight:700;margin-bottom:5vh;color:var(--muted)}\
.slide header svg{width:26px;height:26px;stroke:var(--ink)}\
.slide header .count{margin-left:auto;font:600 11px/1 var(--mono);letter-spacing:.14em}\
.slide h1{font-size:clamp(28px,4.4vw,56px);margin-bottom:4vh;max-width:22ch}\
.slide ul,.slide ol,.slide p,.slide table{font-size:clamp(16px,1.7vw,24px);max-width:60ch}\
.slide table{max-width:none}.slide li{margin:.5em 0}\
.slide .demo{max-width:1000px;font-size:15px}\
.back{text-align:center;padding:16px;font-size:14px}\
@media print{@page{size:landscape;margin:0}body.deck{height:auto;overflow:visible}.slide{min-height:0;height:100vh;page-break-after:always;border:0}.back{display:none}}";

#[cfg(test)]
mod tests {
    use super::*;

    /// What the quickstart stores: fake, like every value of the tutorials.
    const FAKE: &str = "tok-fake-not-a-real-secret";

    fn recorded() -> Recorded {
        Recorded {
            header: "Authorization: Bearer {{vault://my-project/dev/API_TOKEN}}".into(),
            token: FAKE.into(),
            read_back: "api says: hello, caller with header Authorization: Bearer [hidden:vault://my-project/dev/API_TOKEN]".into(),
        }
    }

    #[test]
    fn wraps_at_spaces_and_cuts_a_word_that_is_too_long() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij kl", 4), ["abcd", "efgh", "ij", "kl"]);
        assert_eq!(wrap("short", 80), ["short"]);
    }

    #[test]
    fn the_terminal_shows_both_readings_and_never_more() {
        let svg = terminal(&recorded());
        assert!(svg.contains("Authorization: Bearer tok-fake-not-a-real-secret"));
        assert!(svg.contains("[hidden:vault://my-project/dev/API_TOKEN]"));
        assert!(svg.starts_with("<svg ") && svg.trim_end().ends_with("</svg>"));
    }

    #[test]
    fn the_card_is_an_image_of_the_right_size() {
        let svg = card(&recorded());
        let image = png(&svg).unwrap();
        // The PNG signature, then the width and height in its header.
        assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&image[16..24], [0, 0, 5, 0, 0, 0, 2, 128]);
    }

    #[test]
    fn the_deck_has_the_same_slides_in_both_languages() {
        let (en, pt) = (
            slides(&recorded(), Lang::En, "1.2.3"),
            slides(&recorded(), Lang::Pt, "1.2.3"),
        );
        assert_eq!(en.len(), pt.len());
        let page = deck(&recorded(), Lang::Pt, "1.2.3");
        assert_eq!(page.matches("<section class=\"slide\">").count(), pt.len());
        assert!(page.contains("lang=\"pt-BR\""));
    }
}
