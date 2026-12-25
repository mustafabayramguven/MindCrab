//! Export of notes to standalone HTML and Word (.docx), and the public share page.

use anyhow::Result;
use crab_core::app::App;
use crab_core::note;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use regex::Regex;
use std::fmt::Write as _;
use std::sync::LazyLock;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const DOC_CSS: &str = r#"
:root{color-scheme:light dark;--fg:#1c1b1f;--muted:#5f5d66;--line:#d9d6e0;--bg:#fff;--soft:#f4f2f7;--accent:#6750a4}
@media (prefers-color-scheme:dark){:root{--fg:#e6e1e9;--muted:#aaa5b3;--line:#3a3740;--bg:#141218;--soft:#1f1c24;--accent:#cfbcff}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:17px/1.65 system-ui,-apple-system,"Segoe UI",Roboto,sans-serif}
main{max-width:760px;margin:0 auto;padding:48px 24px 96px}h1,h2,h3,h4{line-height:1.25;margin:1.6em 0 .5em}h1{font-size:2.1em;margin-top:0}
a{color:var(--accent)}img{max-width:100%;border-radius:8px}code{background:var(--soft);padding:.1em .35em;border-radius:5px;font-size:.9em}
pre{background:var(--soft);padding:14px 16px;border-radius:10px;overflow:auto}pre code{background:none;padding:0}
blockquote{margin:1em 0;padding:.2em 1em;border-left:3px solid var(--accent);color:var(--muted)}
table{border-collapse:collapse;width:100%;margin:1em 0;font-size:.95em}th,td{border:1px solid var(--line);padding:6px 10px;text-align:left}th{background:var(--soft)}
.callout{border:1px solid var(--line);border-radius:12px;padding:10px 16px;margin:1em 0;background:var(--soft)}.callout-title{font-weight:600}
.tag{color:var(--accent)}hr{border:0;border-top:1px solid var(--line);margin:2em 0}.meta{color:var(--muted);font-size:.85em;margin-bottom:2em}
@media print{body{font-size:11pt;background:#fff;color:#000}main{max-width:none;padding:0}a{color:#000}pre,table,img,.callout{break-inside:avoid}}
"#;

/// A self-contained HTML page of a rendered note.
pub fn standalone_html(_app: &App, title: &str, body_html: &str) -> String {
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{t}</title><style>{DOC_CSS}</style></head><body><main><h1>{t}</h1>{body}</main></body></html>\n",
        t = esc(title),
        body = strip_title(body_html, title)
    )
}

/// The rendered note usually starts with the same H1 as its title.
fn strip_title<'a>(html: &'a str, title: &str) -> &'a str {
    let t = html.trim_start();
    if let Some(rest) = t.strip_prefix("<h1")
        && let Some(end) = rest.find("</h1>")
    {
        let inner = &rest[..end];
        if inner.ends_with(&format!(">{}", esc(title))) {
            return &rest[end + 5..];
        }
    }
    html
}

/// Public read-only page for a share link. Files linked from the note are served
/// through the share token.
pub fn share_page(title: &str, body_html: &str, token: &str) -> String {
    // Links and embeds only: code samples that mention these paths stay as written.
    let mut body = strip_title(body_html, title).to_string();
    for attr in ["src", "href", "data-src"] {
        for from in ["/api/file/", "/api/artifact/"] {
            body = body.replace(
                &format!(" {attr}=\"{from}"),
                &format!(" {attr}=\"/s/{token}/file/"),
            );
        }
    }
    // Internal links lead nowhere for a visitor, and where the notes are kept is not theirs
    // to know. (Inside tags only: a text can't hold a bare `<`.)
    const TAG: &str = r#"(<[a-z0-9]+(?: [a-z-]+="[^"]*")*?)"#;
    static NOTE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r#"{TAG} data-note="[^"]*""#)).unwrap());
    static HREF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r##"{TAG} href="#/n/[^"]*""##)).unwrap());
    let body = NOTE.replace_all(&body, "$1");
    let body = HREF.replace_all(&body, "$1 data-href=\"\"");
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<meta name=\"robots\" content=\"noindex\"><link rel=\"icon\" href=\"/icon.svg\"><title>{t}</title>\
<link rel=\"stylesheet\" href=\"/vendor/katex/katex.min.css\"><link rel=\"stylesheet\" href=\"/share.css\">\
<script type=\"module\" src=\"/share.js\"></script></head>\
<body><main class=\"markdown\"><h1 class=\"doc-title\">{t}</h1>{body}</main>\
<footer>MindCrab</footer></body></html>\n",
        t = esc(title),
    )
}

// ------------------------------------------------------------------ docx

fn xml(s: &str) -> String {
    // Characters XML 1.0 has no way to write; Word refuses a file that contains them.
    let ok = |c: &char| {
        matches!(c, '\t' | '\n' | '\r') || (*c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}'))
    };
    s.chars()
        .filter(ok)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Default, Clone, Copy)]
struct Fmt {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
}

struct Docx {
    body: String,
    /// Runs of the paragraph being built.
    runs: String,
    style: Option<&'static str>,
    fmt: Fmt,
    lists: Vec<Option<u64>>,
    quote: usize,
    table: Option<Vec<Vec<String>>>,
    in_cell: bool,
    cell: String,
    links: Vec<String>,
    task: Option<bool>,
}

impl Docx {
    fn run(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut rpr = String::new();
        if self.fmt.bold {
            rpr.push_str("<w:b/>");
        }
        if self.fmt.italic {
            rpr.push_str("<w:i/>");
        }
        if self.fmt.strike {
            rpr.push_str("<w:strike/>");
        }
        if self.fmt.code {
            rpr.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\"/><w:shd w:val=\"clear\" w:fill=\"F1EEF6\"/>");
        }
        if self.fmt.link {
            rpr.push_str("<w:color w:val=\"6750A4\"/><w:u w:val=\"single\"/>");
        }
        let target = if self.in_cell {
            &mut self.cell
        } else {
            &mut self.runs
        };
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                target.push_str("<w:r><w:br/></w:r>");
            }
            let _ = write!(
                target,
                "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                if rpr.is_empty() {
                    String::new()
                } else {
                    format!("<w:rPr>{rpr}</w:rPr>")
                },
                xml(part)
            );
        }
    }

    fn flush(&mut self) {
        if self.runs.is_empty() && self.style.is_none() {
            return;
        }
        let mut ppr = String::new();
        let style = self
            .style
            .or(if self.quote > 0 { Some("Quote") } else { None });
        if let Some(s) = style {
            let _ = write!(ppr, "<w:pStyle w:val=\"{s}\"/>");
        }
        if !self.lists.is_empty() && self.style.is_none() {
            let _ = write!(
                ppr,
                "<w:ind w:left=\"{}\" w:hanging=\"300\"/>",
                360 * self.lists.len()
            );
        }
        let _ = write!(
            self.body,
            "<w:p>{}{}</w:p>",
            if ppr.is_empty() {
                String::new()
            } else {
                format!("<w:pPr>{ppr}</w:pPr>")
            },
            self.runs
        );
        self.runs.clear();
        self.style = None;
    }

    fn list_marker(&mut self) -> String {
        let depth = self.lists.len();
        let marker = match self.lists.last_mut() {
            Some(Some(n)) => {
                let m = format!("{n}. ");
                *n += 1;
                m
            }
            _ => ["• ", "◦ ", "▪ "][(depth.max(1) - 1) % 3].to_string(),
        };
        match self.task.take() {
            Some(true) => "☑ ".into(),
            Some(false) => "☐ ".into(),
            None => marker,
        }
    }
}

/// A Word document of the note (headings, paragraphs, lists, quotes, code, tables, links).
pub fn docx(app: &App, path: &str, content: &str) -> Result<Vec<u8>> {
    let (_, body) = note::split_frontmatter(content);
    let title = app.title_of(path);
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    // Smart-table schema comments and wikilinks read better as plain text.
    let body = strip_table_schemas(body);
    let body = simplify_blocks(&body);
    let body = wikilinks_to_text(&body);
    let mut d = Docx {
        body: String::new(),
        runs: String::new(),
        style: None,
        fmt: Fmt::default(),
        lists: Vec::new(),
        quote: 0,
        table: None,
        in_cell: false,
        cell: String::new(),
        links: Vec::new(),
        task: None,
    };
    let starts_with_title = body
        .trim_start()
        .strip_prefix("# ")
        .is_some_and(|l| l.lines().next().unwrap_or("").trim() == title);
    if !starts_with_title {
        d.style = Some("Title");
        d.run(&title);
        d.flush();
    }
    let mut pending_item = false;
    for ev in Parser::new_ext(&body, opts) {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                d.flush();
                d.style = Some(match level {
                    HeadingLevel::H1 => "Heading1",
                    HeadingLevel::H2 => "Heading2",
                    HeadingLevel::H3 => "Heading3",
                    _ => "Heading4",
                });
            }
            Event::End(TagEnd::Heading(_)) => d.flush(),
            Event::Start(Tag::Paragraph) => {
                if !pending_item {
                    d.flush();
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !d.in_cell {
                    d.flush();
                }
                pending_item = false;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                d.flush();
                d.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                d.flush();
                d.quote -= 1;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                d.flush();
                d.style = Some("Code");
                d.fmt.code = true;
            }
            Event::End(TagEnd::CodeBlock) => {
                // Drop the trailing newline of the block.
                if d.runs.ends_with("<w:r><w:br/></w:r>") {
                    let n = d.runs.len() - "<w:r><w:br/></w:r>".len();
                    d.runs.truncate(n);
                }
                d.fmt.code = false;
                d.flush();
            }
            Event::Start(Tag::List(start)) => {
                d.flush();
                d.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                d.flush();
                d.lists.pop();
            }
            Event::Start(Tag::Item) => {
                d.flush();
                pending_item = true;
            }
            Event::TaskListMarker(done) => {
                d.task = Some(done);
            }
            Event::End(TagEnd::Item) => {
                d.flush();
                pending_item = false;
            }
            Event::Start(Tag::Emphasis) => d.fmt.italic = true,
            Event::End(TagEnd::Emphasis) => d.fmt.italic = false,
            Event::Start(Tag::Strong) => d.fmt.bold = true,
            Event::End(TagEnd::Strong) => d.fmt.bold = false,
            Event::Start(Tag::Strikethrough) => d.fmt.strike = true,
            Event::End(TagEnd::Strikethrough) => d.fmt.strike = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                d.fmt.link = true;
                d.links.push(dest_url.to_string());
            }
            Event::End(TagEnd::Link) => {
                d.fmt.link = false;
                if let Some(u) = d.links.pop()
                    && u.starts_with("http")
                {
                    d.run(&format!(" ({u})"));
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                d.run(&format!("[image: {}]", note::percent_decode(&dest_url)));
            }
            Event::Start(Tag::Table(_)) => {
                d.flush();
                d.table = Some(Vec::new());
            }
            Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                if let Some(t) = d.table.as_mut() {
                    t.push(Vec::new());
                }
            }
            Event::Start(Tag::TableCell) => {
                d.in_cell = true;
                d.cell.clear();
            }
            Event::End(TagEnd::TableCell) => {
                d.in_cell = false;
                let c = std::mem::take(&mut d.cell);
                if let Some(row) = d.table.as_mut().and_then(|t| t.last_mut()) {
                    row.push(c);
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(rows) = d.table.take() {
                    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
                    let w = 9000 / cols;
                    d.body.push_str("<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr><w:tblGrid>");
                    for _ in 0..cols {
                        let _ = write!(d.body, "<w:gridCol w:w=\"{w}\"/>");
                    }
                    d.body.push_str("</w:tblGrid>");
                    for (ri, row) in rows.iter().enumerate() {
                        d.body.push_str("<w:tr>");
                        for ci in 0..cols {
                            let c = row.get(ci).cloned().unwrap_or_default();
                            let shade = if ri == 0 {
                                "<w:shd w:val=\"clear\" w:fill=\"EEEAF4\"/>"
                            } else {
                                ""
                            };
                            let _ = write!(
                                d.body,
                                "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{shade}</w:tcPr><w:p>{c}</w:p></w:tc>"
                            );
                        }
                        d.body.push_str("</w:tr>");
                    }
                    d.body.push_str("</w:tbl><w:p/>");
                }
            }
            Event::Text(t) => {
                if pending_item && !d.lists.is_empty() && d.runs.is_empty() && !d.in_cell {
                    let m = d.list_marker();
                    let f = d.fmt;
                    d.fmt = Fmt::default();
                    d.run(&m);
                    d.fmt = f;
                }
                d.run(&t);
            }
            Event::Code(t) => {
                d.fmt.code = true;
                d.run(&t);
                d.fmt.code = false;
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                d.fmt.code = true;
                d.run(&t);
                d.fmt.code = false;
            }
            Event::SoftBreak => d.run(" "),
            Event::HardBreak => d.run("\n"),
            Event::Rule => {
                d.flush();
                d.body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"BBBBBB\"/></w:pBdr></w:pPr></w:p>");
            }
            Event::FootnoteReference(l) => d.run(&format!("[{l}]")),
            Event::InlineHtml(h) => {
                let t = h.trim().to_lowercase();
                if t.starts_with("<br") {
                    d.run("\n");
                } else if !t.starts_with("<!--") && !is_tag(&t) {
                    // Text in angle brackets (`<x>`), not markup.
                    d.run(&h);
                }
            }
            _ => {}
        }
    }
    d.flush();
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{}\
<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        d.body
    );
    let mut z = ZipWriter::default();
    z.add("[Content_Types].xml", CONTENT_TYPES.as_bytes());
    z.add("_rels/.rels", RELS.as_bytes());
    z.add("word/document.xml", document.as_bytes());
    z.add("word/_rels/document.xml.rels", DOC_RELS.as_bytes());
    z.add("word/styles.xml", STYLES.as_bytes());
    z.add(
        "docProps/core.xml",
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:creator>MindCrab</dc:creator></cp:coreProperties>",
            xml(&title)
        )
        .as_bytes(),
    );
    Ok(z.finish())
}

/// Looks like a real HTML tag (dropped from Word output) rather than text in angle brackets.
fn is_tag(t: &str) -> bool {
    const TAGS: &[&str] = &[
        "span", "div", "b", "i", "u", "s", "sup", "sub", "mark", "a", "img", "kbd", "small",
        "font", "p", "em", "strong", "details", "summary", "iframe",
    ];
    let name: String = t
        .trim_start_matches(['<', '/'])
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    TAGS.contains(&name.as_str())
}

fn strip_table_schemas(s: &str) -> String {
    s.split('\n')
        .filter(|l| {
            let t = l.trim();
            !(t.starts_with("<!--") && t.contains(crab_core::tables::MARKER) && t.ends_with("-->"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn wikilinks_to_text(s: &str) -> String {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(!?)\[\[([^\]|#]+)(?:#[^\]|]*)?(?:\|([^\]]+))?\]\]").expect("re")
    });
    RE.replace_all(s, |c: &regex::Captures| {
        let target = c[2].trim();
        if !c[1].is_empty() {
            // Embeds (images, designs, notes) can't come along: name them.
            return format!("[{}]", target.rsplit('/').next().unwrap_or(target));
        }
        c.get(3)
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| note::stem(target).to_string())
    })
    .into_owned()
}

/// Charts, HTML blocks and callout markers as plain text for Word.
fn simplify_blocks(s: &str) -> String {
    let mut out = Vec::new();
    let mut lines = s.split('\n').peekable();
    while let Some(l) = lines.next() {
        let t = l.trim_start();
        let lang = t.strip_prefix("```").map(str::trim);
        if let Some(lang @ ("chart" | "html" | "embed" | "base")) = lang {
            let mut body = Vec::new();
            for b in lines.by_ref() {
                if b.trim_start().starts_with("```") {
                    break;
                }
                body.push(b);
            }
            let label = match lang {
                "chart" => {
                    let title = body
                        .iter()
                        .find_map(|b| b.trim().strip_prefix("title:"))
                        .map(|x| x.trim().to_string())
                        .unwrap_or_default();
                    format!("[📊 {}]", if title.is_empty() { "Chart" } else { &title })
                }
                "embed" => format!("[{}]", body.first().map(|b| b.trim()).unwrap_or("")),
                "html" => "[HTML]".to_string(),
                _ => "[Base]".to_string(),
            };
            out.push(label);
            continue;
        }
        static CALLOUT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"^(\s*>\s*)\[!([\w-]+)\][+-]?\s*(.*)$").expect("re")
        });
        if let Some(c) = CALLOUT.captures(l) {
            let title = if c[3].trim().is_empty() {
                let k = &c[2];
                let mut ch = k.chars();
                ch.next()
                    .map(|f| f.to_uppercase().collect::<String>() + ch.as_str())
                    .unwrap_or_default()
            } else {
                c[3].trim().to_string()
            };
            out.push(format!("{}**{}**", &c[1], title));
            continue;
        }
        static HL: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"==([^=\n]+)==").expect("re"));
        let mut line = HL.replace_all(l, "$1").into_owned();
        if line.trim_start().starts_with('|') {
            line = line
                .replace("| [x] |", "| ☑ |")
                .replace("| [X] |", "| ☑ |")
                .replace("| [ ] |", "| ☐ |");
            // Twice: a replacement consumes the `|` the next cell starts with.
            line = line
                .replace("| [x] |", "| ☑ |")
                .replace("| [X] |", "| ☑ |")
                .replace("| [ ] |", "| ☐ |");
        }
        out.push(line);
    }
    out.join("\n")
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;

const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="tr-TR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:sz w:val="48"/><w:b/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="280" w:after="100"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="30"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="26"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:basedOn w:val="Normal"/><w:pPr><w:keepNext/><w:outlineLvl w:val="3"/></w:pPr><w:rPr><w:b/><w:i/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="567"/><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="6750A4"/></w:pBdr></w:pPr><w:rPr><w:i/><w:color w:val="555555"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:fill="F4F2F7"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:color="BFBAC8"/><w:left w:val="single" w:sz="4" w:color="BFBAC8"/><w:bottom w:val="single" w:sz="4" w:color="BFBAC8"/><w:right w:val="single" w:sz="4" w:color="BFBAC8"/><w:insideH w:val="single" w:sz="4" w:color="BFBAC8"/><w:insideV w:val="single" w:sz="4" w:color="BFBAC8"/></w:tblBorders><w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#;

// ------------------------------------------------------------------ minimal zip (stored)

#[derive(Default)]
struct ZipWriter {
    data: Vec<u8>,
    central: Vec<u8>,
    count: u16,
}

fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::LazyLock<[u32; 256]> = std::sync::LazyLock::new(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    });
    let mut c = !0u32;
    for b in bytes {
        c = TABLE[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

impl ZipWriter {
    fn add(&mut self, name: &str, bytes: &[u8]) {
        let crc = crc32(bytes);
        let off = self.data.len() as u32;
        let n = name.as_bytes();
        let len = bytes.len() as u32;
        // DOS date 2026-01-01 00:00.
        let (time, date) = (0u16, ((2026 - 1980) << 9 | 1 << 5 | 1) as u16);
        let mut h = Vec::new();
        h.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        h.extend_from_slice(&20u16.to_le_bytes());
        h.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        h.extend_from_slice(&0u16.to_le_bytes()); // stored
        h.extend_from_slice(&time.to_le_bytes());
        h.extend_from_slice(&date.to_le_bytes());
        h.extend_from_slice(&crc.to_le_bytes());
        h.extend_from_slice(&len.to_le_bytes());
        h.extend_from_slice(&len.to_le_bytes());
        h.extend_from_slice(&(n.len() as u16).to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes());
        self.data.extend_from_slice(&h);
        self.data.extend_from_slice(n);
        self.data.extend_from_slice(bytes);
        let c = &mut self.central;
        c.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&20u16.to_le_bytes());
        c.extend_from_slice(&0x0800u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&time.to_le_bytes());
        c.extend_from_slice(&date.to_le_bytes());
        c.extend_from_slice(&crc.to_le_bytes());
        c.extend_from_slice(&len.to_le_bytes());
        c.extend_from_slice(&len.to_le_bytes());
        c.extend_from_slice(&(n.len() as u16).to_le_bytes());
        c.extend_from_slice(&[0u8; 8]); // extra, comment, disk, internal attrs
        c.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        c.extend_from_slice(&off.to_le_bytes());
        c.extend_from_slice(n);
        self.count += 1;
    }

    fn finish(mut self) -> Vec<u8> {
        let off = self.data.len() as u32;
        let size = self.central.len() as u32;
        self.data.extend_from_slice(&self.central);
        self.data.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        self.data.extend_from_slice(&[0u8; 4]);
        self.data.extend_from_slice(&self.count.to_le_bytes());
        self.data.extend_from_slice(&self.count.to_le_bytes());
        self.data.extend_from_slice(&size.to_le_bytes());
        self.data.extend_from_slice(&off.to_le_bytes());
        self.data.extend_from_slice(&0u16.to_le_bytes());
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crab_core::app::Settings;

    #[test]
    fn a_shared_page_does_not_name_other_notes() {
        let h = share_page(
            "T",
            r##"<p><a class="wikilink" data-note="Ozel/Plan.md" data-anchor="" href="#/n/Ozel/Plan.md">plan</a>
<a href="#/n/Ozel/B.md">b</a> <a href="https://x.org/README.md">web</a> <img src="/api/file/a.png"> data-note="yazi"</p>"##,
            "tok",
        );
        assert!(!h.contains("Ozel"), "{h}");
        assert!(h.contains("https://x.org/README.md") && h.contains("/s/tok/file/a.png"));
        assert!(h.contains(r#" data-note="yazi"</p>"#), "text stays: {h}");
    }

    #[test]
    fn crc_and_docx() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let d = tempfile::tempdir().unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        let md = "# Plan\n\nHello **bold** and [[Other|link]] & <x>.\n\n- a\n- [x] done\n\n1. one\n2. two\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n";
        let bytes = docx(&app, "Plan.md", md).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        let s = String::from_utf8_lossy(&bytes);
        assert!(
            s.contains("Heading1")
                && s.contains("&amp;")
                && s.contains("&lt;x&gt;")
                && s.contains("link")
        );
        assert!(s.contains("☑ ") && s.contains("2. ") && s.contains("<w:tbl>"));
        assert!(!s.contains("<dc:title>") || s.contains("<dc:title>Plan</dc:title>"));
        // Central directory: 6 entries, each entry header 46 bytes + name.
        let eocd = bytes.len() - 22;
        assert_eq!(&bytes[eocd..eocd + 4], &[0x50, 0x4b, 0x05, 0x06]);
        let cd_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
        let cd_off = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
        assert_eq!(cd_off + cd_size, eocd);
        let mut at = cd_off;
        for _ in 0..6 {
            assert_eq!(&bytes[at..at + 4], &[0x50, 0x4b, 0x01, 0x02]);
            let n = u16::from_le_bytes(bytes[at + 28..at + 30].try_into().unwrap()) as usize;
            let off = u32::from_le_bytes(bytes[at + 42..at + 46].try_into().unwrap()) as usize;
            assert_eq!(&bytes[off..off + 4], &[0x50, 0x4b, 0x03, 0x04]);
            at += 46 + n;
        }
        assert_eq!(at, eocd);
    }
}
