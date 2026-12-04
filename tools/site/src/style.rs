//! The look of the site: black ink, hairlines and one grey, as in the vault
//! theme of `deploy/ui-theme`. Colours follow the reader's light or dark
//! setting. No script, no web font.

pub const CSS: &str = r#":root {
  --ink: #111111;
  --ground: #ffffff;
  --hair: #e6e6e8;
  --muted: #737377;
  --wash: #f4f4f5;
  --sans: ui-sans-serif, system-ui, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  --mono: ui-monospace, "SF Mono", Menlo, Consolas, "Liberation Mono", monospace;
}
@media (prefers-color-scheme: dark) {
  :root { --ink: #f4f4f5; --ground: #111111; --hair: #2c2c30; --muted: #9a9aa0; --wash: #1c1c1f; }
}
* { box-sizing: border-box; }
html { color-scheme: light dark; }
body { margin: 0; background: var(--ground); color: var(--ink); font: 16px/1.6 var(--sans); }
a { color: inherit; text-decoration: underline; text-decoration-color: var(--muted); text-underline-offset: 3px; }
a:hover { text-decoration-color: var(--ink); }

.top { display: flex; align-items: center; gap: 16px; padding: 12px 20px; border-bottom: 1px solid var(--hair); }
.top .brand { display: flex; align-items: center; gap: 10px; font-weight: 700; font-size: 18px; letter-spacing: -0.3px; text-decoration: none; }
.top .brand svg { width: 28px; height: 28px; stroke: var(--ink); }
.top .spacer { flex: 1; }
.top a.plain { text-decoration: none; font: 600 11px/1 var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--muted); }
.top a.plain:hover { color: var(--ink); }

.frame { display: grid; grid-template-columns: 260px minmax(0, 1fr); max-width: 1180px; margin: 0 auto; }
nav.side { padding: 24px 20px 48px; border-right: 1px solid var(--hair); min-height: calc(100vh - 53px); }
nav.side p { margin: 22px 0 6px; font: 600 11px/1 var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--muted); }
nav.side p:first-child { margin-top: 0; }
nav.side a { display: block; padding: 4px 10px; text-decoration: none; border-left: 3px solid transparent; color: var(--ink); font-size: 14.5px; }
nav.side a:hover { background: var(--wash); }
nav.side a.here { border-left-color: var(--ink); font-weight: 600; }

main { padding: 32px 40px 72px; max-width: 820px; min-width: 0; }
main.home { max-width: 900px; }
h1 { font-size: 34px; line-height: 1.15; letter-spacing: -0.8px; margin: 0 0 20px; }
h2 { font-size: 23px; letter-spacing: -0.3px; margin: 44px 0 12px; padding-top: 20px; border-top: 1px solid var(--hair); }
h3 { font-size: 18px; margin: 30px 0 8px; }
h4 { font-size: 16px; margin: 24px 0 6px; }
h1 a.anchor, h2 a.anchor, h3 a.anchor, h4 a.anchor { margin-left: 8px; color: var(--muted); text-decoration: none; opacity: 0; }
h1:hover a.anchor, h2:hover a.anchor, h3:hover a.anchor, h4:hover a.anchor { opacity: 1; }
p, ul, ol { margin: 0 0 16px; }
li { margin: 4px 0; }
code { font: 0.9em var(--mono); background: var(--wash); padding: 1px 5px; border-radius: 4px; }
pre { margin: 0 0 20px; padding: 14px 16px; border: 1px solid var(--hair); border-radius: 4px; overflow-x: auto; font: 13px/1.55 var(--mono); background: var(--ground); }
pre code { background: none; padding: 0; font: inherit; }
pre.mermaid { border-style: dashed; }
.table { overflow-x: auto; margin: 0 0 20px; }
table { border-collapse: collapse; width: 100%; font-size: 14.5px; }
th, td { text-align: left; vertical-align: top; padding: 8px 12px; border-bottom: 1px solid var(--hair); }
th { font: 600 11px/1.4 var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--muted); border-bottom-color: var(--ink); }
blockquote, .markdown-alert { margin: 0 0 20px; padding: 12px 16px; border: 1px solid var(--hair); border-left: 3px solid var(--ink); border-radius: 4px; }
blockquote p:last-child, .markdown-alert p:last-child { margin-bottom: 0; }
.markdown-alert-title { font: 600 11px/1 var(--mono); letter-spacing: .14em; text-transform: uppercase; margin-bottom: 8px; }
hr { border: 0; border-top: 1px solid var(--hair); margin: 32px 0; }

.kh-yes { font-weight: 600; }
.kh-no { text-decoration: underline; text-decoration-style: dotted; }
.kh-unk { color: var(--muted); }

.lede { font-size: 19px; line-height: 1.5; margin-bottom: 20px; }
.actions { display: flex; flex-wrap: wrap; gap: 10px; margin: 0 0 32px; }
.actions a { padding: 9px 16px; border: 1px solid var(--ink); border-radius: 4px; text-decoration: none; font-weight: 600; font-size: 14.5px; }
.actions a:first-child { background: var(--ink); color: var(--ground); }
.demo { border: 1px solid var(--ink); border-radius: 4px; margin: 0 0 12px; }
.demo .pane { padding: 14px 16px; border-bottom: 1px solid var(--hair); }
.demo .pane:last-child { border-bottom: 0; }
.demo .who { margin: 0 0 6px; font: 600 11px/1 var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--muted); }
.demo pre { margin: 0; padding: 0; border: 0; white-space: pre-wrap; word-break: break-word; }
.demo .value { background: var(--wash); padding: 1px 4px; border-radius: 3px; }
.demo .hidden { background: var(--ink); color: var(--ground); padding: 1px 5px; border-radius: 3px; }
.caption { color: var(--muted); font-size: 14px; margin-bottom: 32px; }

.pager { display: flex; justify-content: space-between; gap: 16px; margin-top: 56px; padding-top: 20px; border-top: 1px solid var(--hair); font-size: 14.5px; }
.pager a { text-decoration: none; }
.pager span { display: block; font: 600 11px/1.6 var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--muted); }
footer { padding: 20px; border-top: 1px solid var(--hair); color: var(--muted); font-size: 13.5px; text-align: center; }

@media (max-width: 860px) {
  .frame { grid-template-columns: 1fr; }
  nav.side { min-height: 0; border-right: 0; border-bottom: 1px solid var(--hair); padding: 12px 20px; }
  nav.side details > summary { cursor: pointer; font: 600 11px/2 var(--mono); letter-spacing: .14em; text-transform: uppercase; }
  main { padding: 24px 20px 56px; }
  h1 { font-size: 28px; }
}
@media (min-width: 861px) {
  nav.side details > summary { display: none; }
}
"#;

/// The mark: a rounded square with a keyhole, drawn in lines.
pub const MARK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="6" y="6" width="52" height="52" rx="14"/><circle cx="32" cy="27" r="8"/><path d="M28.5 33 L26 46 L38 46 L35.5 33"/></svg>"#;

/// The same mark, filled, for the browser tab.
pub const FAVICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="2" y="2" width="60" height="60" rx="14" fill="#111111"/><circle cx="32" cy="26" r="9" fill="#ffffff"/><path d="M28 32 L25 48 L39 48 L36 32 Z" fill="#ffffff"/></svg>"##;
