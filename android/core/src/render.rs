//! Markdown → HTML for the note reader (a WebView with JavaScript off).
//! Raw HTML in notes is shown as text, wikilinks become `mindcrab:` links the app
//! resolves itself, and frontmatter is left out.

use pulldown_cmark::{Event, Options, Parser, html};
use regex::Regex;
use std::sync::LazyLock;

static WIKI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(!?)\[\[([^\]\|#\^\n]*)([#\^][^\]\|\n]*)?(?:\|([^\]\n]+))?\]\]").unwrap()
});
static HIGHLIGHT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"==([^=\n]+)==").unwrap());

pub fn strip_frontmatter(content: &str) -> &str {
    let Some(rest) = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))
    else {
        return content;
    };
    let mut pos = 0;
    for line in rest.split_inclusive('\n') {
        let t = line.trim_end();
        pos += line.len();
        if t == "---" || t == "..." {
            return &rest[pos..];
        }
    }
    content
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn md_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\[]*_`<>".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Rewrites `[[Target#Heading|label]]` outside code into ordinary Markdown links.
fn wikilinks(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut fence = false;
    for line in md.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            out.push_str(line);
            continue;
        }
        if fence || !line.contains("[[") {
            out.push_str(line);
            continue;
        }
        let replaced = WIKI.replace_all(line, |c: &regex::Captures| {
            let target = c[2].trim();
            let label = c
                .get(4)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_else(|| {
                    let base = target.rsplit('/').next().unwrap_or(target);
                    base.strip_suffix(".md").unwrap_or(base).to_string()
                });
            let label = if label.is_empty() {
                "↗".to_string()
            } else {
                label
            };
            let prefix = if &c[1] == "!" { "↪ " } else { "" };
            format!(
                "[{prefix}{}](mindcrab:note?t={})",
                md_escape(&label),
                percent_encode(target)
            )
        });
        out.push_str(&replaced);
    }
    out
}

pub fn to_html(content: &str) -> String {
    let body = strip_frontmatter(content);
    let md = wikilinks(body);
    let md = HIGHLIGHT.replace_all(&md, "**$1**");
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_GFM);
    let events = Parser::new_ext(&md, opts).map(|e| match e {
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_links_and_escapes_html() {
        let h = to_html(
            "---\na: 1\n---\n# T\nSee [[Spor/Plan#Gün|plan]] <script>x</script>\n```\n[[not]]\n```\n",
        );
        assert!(h.contains("<h1>T</h1>"));
        assert!(h.contains(r#"href="mindcrab:note?t=Spor/Plan""#), "{h}");
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("[[not]]"));
        assert!(!h.contains("a: 1"));
    }
}
