//! Docs-style features on top of the notes: comment threads, suggested edits,
//! section edits, smart tables, HTML artifacts and share links.

use crate::collab::{CollabExt, Comment, Share, Suggestion};
use crab_core::app::{AResult, App, AppError, WriteResult};
use crab_core::note;
use crab_core::tables::{self, Table};
use crab_core::vault::Vault;
use serde_json::{Value, json};

/// Largest HTML artifact accepted.
pub const MAX_ARTIFACT_BYTES: usize = 5 << 20;
const MAX_COMMENT: usize = 20_000;

fn bad(m: impl Into<String>) -> AppError {
    AppError::BadRequest(m.into())
}

/// A heading line: (level, text).
pub fn heading(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_end();
    let level = t.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &t[level..];
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some((level, rest.trim().trim_end_matches('#').trim()))
}

/// Lines of the section under `title`: (heading line, first body line, end line).
pub fn find_section(content: &str, title: &str) -> Option<(usize, usize, usize)> {
    let lines: Vec<&str> = content.split('\n').collect();
    let want = title.trim().trim_start_matches('#').trim().to_lowercase();
    let mut fence: Option<&str> = None;
    let mut found: Option<(usize, usize)> = None;
    let body_start = note::split_frontmatter(content)
        .0
        .map(|fm| fm.split('\n').count() + 1)
        .unwrap_or(0);
    for (i, l) in lines.iter().enumerate().skip(body_start) {
        let t = l.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(&t[..3]);
            continue;
        }
        if let Some((lvl, text)) = heading(l) {
            match found {
                Some((start, level)) if lvl <= level => return Some((start, start + 1, i)),
                None if text.to_lowercase() == want => found = Some((i, lvl)),
                _ => {}
            }
        }
    }
    found.map(|(s, _)| (s, s + 1, lines.len()))
}

/// Headings of a note, for outlines: (line, level, text).
pub fn outline(content: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for (i, l) in content.split('\n').enumerate() {
        let t = l.trim_start();
        if let Some(f) = fence {
            if t.starts_with(f) {
                fence = None;
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = Some(&t[..3]);
            continue;
        }
        if let Some((lvl, text)) = heading(l) {
            out.push((i, lvl, text.to_string()));
        }
    }
    // Frontmatter keys are no headings.
    if let (Some(fm), _) = note::split_frontmatter(content) {
        let n = fm.split('\n').count() + 1;
        out.retain(|(i, _, _)| *i > n);
    }
    out
}

pub trait DocsExt {
    fn edit_section(
        &self,
        path: &str,
        title: &str,
        action: &str,
        text: &str,
        expected_hash: Option<&str>,
        source: &str,
    ) -> AResult<WriteResult>;
    fn tables(&self, path: &str) -> AResult<(String, String, Vec<Table>)>;
    fn update_table(
        &self,
        path: &str,
        which: Option<&str>,
        ops: &[Value],
        expected_hash: Option<&str>,
        source: &str,
    ) -> AResult<(WriteResult, Table)>;
    fn create_table(
        &self,
        path: &str,
        id: Option<&str>,
        columns: &Value,
        rows: &Value,
        heading: Option<&str>,
        source: &str,
    ) -> AResult<WriteResult>;
    fn list_comments(&self, path: &str, resolved: bool) -> AResult<Vec<Comment>>;
    #[allow(clippy::too_many_arguments)]
    fn add_comment(
        &self,
        path: &str,
        parent: Option<i64>,
        quote: &str,
        prefix: &str,
        suffix: &str,
        body: &str,
        author: &str,
    ) -> AResult<Comment>;
    fn edit_comment(&self, id: i64, body: &str, source: &str) -> AResult<()>;
    fn delete_comment(&self, id: i64, source: &str) -> AResult<()>;
    fn resolve_comment(&self, id: i64, resolved: bool, source: &str) -> AResult<()>;
    fn react(&self, id: i64, emoji: &str, author: &str) -> AResult<bool>;
    fn suggest(
        &self,
        path: &str,
        old: &str,
        new: &str,
        reason: &str,
        author: &str,
    ) -> AResult<Suggestion>;
    fn list_suggestions(&self, path: Option<&str>, pending: bool) -> AResult<Vec<Suggestion>>;
    fn decide_suggestion(
        &self,
        id: i64,
        accept: bool,
        source: &str,
    ) -> AResult<Option<WriteResult>>;
    fn write_artifact(&self, path: &str, html: &str, source: &str) -> AResult<String>;
    fn create_share(&self, path: &str, days: Option<i64>) -> AResult<Share>;
    fn shares(&self, path: Option<&str>) -> AResult<Vec<Share>>;
    fn delete_share(&self, token: &str) -> AResult<()>;
    fn shared_note(&self, token: &str) -> AResult<(String, String, String)>;
    fn doc_meta(&self, path: &str) -> AResult<Value>;
}

fn note_content(app: &App, path: &str) -> AResult<(String, String)> {
    let path = app.find_note(path)?;
    let content = app.vault.read(&path)?;
    Ok((path, content))
}

fn comment_path(app: &App, id: i64) -> AResult<String> {
    app.idx()
        .comment(id)?
        .map(|c| c.path)
        .ok_or_else(|| AppError::NotFound(format!("comment {id} not found")))
}

impl DocsExt for App {
    // ------------------------------------------------------------ sections

    /// Edits the section under a heading: replace its body, append/prepend to it,
    /// insert a new section after it, or delete it (heading included).
    fn edit_section(
        &self,
        path: &str,
        title: &str,
        action: &str,
        text: &str,
        expected_hash: Option<&str>,
        source: &str,
    ) -> AResult<WriteResult> {
        let path = self.find_note(path)?;
        let _w = self.wlock();
        let content = self.vault.read(&path)?;
        if let Some(h) = expected_hash.filter(|h| !h.is_empty())
            && crab_core::index::hash(&content) != h
        {
            return Err(AppError::Conflict(format!(
                "{path} changed since you read it; re-read and try again"
            )));
        }
        let (head, _, full_end) = find_section(&content, title).ok_or_else(|| {
            let hs: Vec<String> = outline(&content).into_iter().map(|(_, _, t)| t).collect();
            bad(format!(
                "no heading '{title}' in {path} (headings: {})",
                if hs.is_empty() {
                    "none".into()
                } else {
                    hs.join(" · ")
                }
            ))
        })?;
        let lines: Vec<&str> = content.split('\n').collect();
        // The section's own text ends at the next heading of any level (its subsections stay).
        let own_end = outline(&content)
            .into_iter()
            .map(|(i, _, _)| i)
            .find(|i| *i > head)
            .unwrap_or(lines.len())
            .min(full_end);
        let text = text.trim_matches('\n');
        let trim = |v: &[&str]| -> Vec<String> {
            let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect();
            while v.last().is_some_and(|l| l.trim().is_empty()) {
                v.pop();
            }
            while v.first().is_some_and(|l| l.trim().is_empty()) {
                v.remove(0);
            }
            v
        };
        let body = trim(&lines[head + 1..own_end]);
        let (cut_end, new_body): (usize, Vec<String>) = match action {
            "replace" => (
                own_end,
                if text.is_empty() {
                    vec![]
                } else {
                    vec![text.to_string()]
                },
            ),
            "append" => {
                let mut v = body.clone();
                if !v.is_empty() && !is_list_continuation(&v, text) {
                    v.push(String::new());
                }
                v.push(text.to_string());
                (own_end, v)
            }
            "prepend" => {
                let mut v = vec![text.to_string()];
                if let Some(first) = body.first()
                    && !is_list_continuation(&v, first)
                {
                    v.push(String::new());
                }
                v.extend(body.iter().cloned());
                (own_end, v)
            }
            "insert_after" => {
                let mut whole = trim(&lines[head + 1..full_end]);
                if !whole.is_empty() {
                    whole.push(String::new());
                }
                whole.push(text.to_string());
                (full_end, whole)
            }
            "delete" => (full_end, vec![]),
            other => {
                return Err(bad(format!(
                    "action must be replace, append, prepend, insert_after or delete (got '{other}')"
                )));
            }
        };
        let mut out: Vec<String> = lines[..head].iter().map(|s| s.to_string()).collect();
        if action != "delete" {
            out.push(lines[head].to_string());
            if !new_body.is_empty() {
                out.push(String::new());
                out.extend(new_body);
            }
        } else {
            while out.last().is_some_and(|l| l.trim().is_empty()) {
                out.pop();
            }
        }
        let rest = trim(&lines[cut_end..]);
        if !rest.is_empty() {
            out.push(String::new());
            out.extend(rest);
        }
        let mut updated = out.join("\n");
        updated.push('\n');
        let hash = self.persist(&path, &updated, source)?;
        Ok(WriteResult {
            path,
            hash,
            created: false,
        })
    }

    // ------------------------------------------------------------ tables

    fn tables(&self, path: &str) -> AResult<(String, String, Vec<Table>)> {
        let (path, content) = note_content(self, path)?;
        let t = tables::find(&content);
        Ok((path, crab_core::index::hash(&content), t))
    }

    fn update_table(
        &self,
        path: &str,
        which: Option<&str>,
        ops: &[Value],
        expected_hash: Option<&str>,
        source: &str,
    ) -> AResult<(WriteResult, Table)> {
        let path = self.find_note(path)?;
        let _w = self.wlock();
        let content = self.vault.read(&path)?;
        if let Some(h) = expected_hash.filter(|h| !h.is_empty())
            && crab_core::index::hash(&content) != h
        {
            return Err(AppError::Conflict(format!(
                "{path} changed since you read it; re-read and try again"
            )));
        }
        let all = tables::find(&content);
        let mut t = tables::pick(&all, which).map_err(bad)?.clone();
        if ops.is_empty() {
            return Err(bad("no operations"));
        }
        for (i, op) in ops.iter().enumerate() {
            t.apply(op)
                .map_err(|e| bad(format!("operation {}: {e}", i + 1)))?;
        }
        let updated = tables::splice(&content, t.start, t.end, &t.to_markdown());
        let hash = self.persist(&path, &updated, source)?;
        let fresh = tables::find(&updated).into_iter().nth(t.index).unwrap_or(t);
        Ok((
            WriteResult {
                path,
                hash,
                created: false,
            },
            fresh,
        ))
    }

    /// Adds a smart table to a note (at the end, or under a heading). Creates the note if needed.
    fn create_table(
        &self,
        path: &str,
        id: Option<&str>,
        columns: &Value,
        rows: &Value,
        heading: Option<&str>,
        source: &str,
    ) -> AResult<WriteResult> {
        let t = Table::new(id, columns, rows).map_err(bad)?;
        if let Some(id) = id
            && let Ok((_, _, existing)) = self.tables(path)
            && existing.iter().any(|x| x.id.as_deref() == Some(id))
        {
            return Err(AppError::Conflict(format!(
                "a table '{id}' already exists in this note"
            )));
        }
        self.append(path, &t.to_markdown(), heading, source)
    }

    // ------------------------------------------------------------ comments

    fn list_comments(&self, path: &str, resolved: bool) -> AResult<Vec<Comment>> {
        let path = self.find_note(path)?;
        Ok(self.idx().comments(&path, resolved)?)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_comment(
        &self,
        path: &str,
        parent: Option<i64>,
        quote: &str,
        prefix: &str,
        suffix: &str,
        body: &str,
        author: &str,
    ) -> AResult<Comment> {
        let body = body.trim();
        if body.is_empty() {
            return Err(bad("empty comment"));
        }
        if body.len() > MAX_COMMENT || quote.len() > MAX_COMMENT {
            return Err(bad("comment too long"));
        }
        let (path, parent, quote) = match parent {
            Some(p) => {
                let root = self
                    .idx()
                    .comment(p)?
                    .ok_or_else(|| AppError::NotFound(format!("comment {p} not found")))?;
                let root_id = root.parent.unwrap_or(root.id);
                (root.path, Some(root_id), String::new())
            }
            None => {
                let (path, content) = note_content(self, path)?;
                let q = quote.trim();
                if !q.is_empty() && !content.contains(q) {
                    return Err(bad(
                        "quote was not found in the note (it must match the text exactly)",
                    ));
                }
                (path, None, q.to_string())
            }
        };
        let idx = self.idx();
        let id = idx.add_comment(&path, parent, &quote, prefix, suffix, body, author)?;
        let c = idx.comment(id)?.expect("just added");
        drop(idx);
        self.emit("comments", &path, author);
        Ok(c)
    }

    fn edit_comment(&self, id: i64, body: &str, source: &str) -> AResult<()> {
        let path = comment_path(self, id)?;
        if body.trim().is_empty() || body.len() > MAX_COMMENT {
            return Err(bad("bad comment"));
        }
        self.idx().edit_comment(id, body.trim())?;
        self.emit("comments", &path, source);
        Ok(())
    }

    fn delete_comment(&self, id: i64, source: &str) -> AResult<()> {
        let path = comment_path(self, id)?;
        self.idx().delete_comment(id)?;
        self.emit("comments", &path, source);
        Ok(())
    }

    fn resolve_comment(&self, id: i64, resolved: bool, source: &str) -> AResult<()> {
        let c = self
            .idx()
            .comment(id)?
            .ok_or_else(|| AppError::NotFound(format!("comment {id} not found")))?;
        let root = c.parent.unwrap_or(c.id);
        self.idx()
            .resolve_comment(root, resolved.then_some(source))?;
        self.emit("comments", &c.path, source);
        Ok(())
    }

    fn react(&self, id: i64, emoji: &str, author: &str) -> AResult<bool> {
        let emoji = emoji.trim();
        if emoji.is_empty() || emoji.chars().count() > 8 {
            return Err(bad("one emoji"));
        }
        let path = comment_path(self, id)?;
        let on = self.idx().toggle_reaction(id, emoji, author)?;
        self.emit("comments", &path, author);
        Ok(on)
    }

    // ------------------------------------------------------------ suggestions

    fn suggest(
        &self,
        path: &str,
        old: &str,
        new: &str,
        reason: &str,
        author: &str,
    ) -> AResult<Suggestion> {
        let (path, content) = note_content(self, path)?;
        if old.is_empty() {
            return Err(bad("old_text must not be empty"));
        }
        if old == new {
            return Err(bad("old_text and new_text are the same"));
        }
        match content.matches(old).count() {
            0 => {
                return Err(bad(
                    "old_text was not found in the note (it must match exactly)",
                ));
            }
            1 => {}
            n => {
                return Err(bad(format!(
                    "old_text appears {n} times; include more surrounding text"
                )));
            }
        }
        let idx = self.idx();
        let id = idx.add_suggestion(&path, author, old, new, reason.trim())?;
        let s = idx.suggestion(id)?.expect("just added");
        drop(idx);
        self.emit("suggestions", &path, author);
        Ok(s)
    }

    fn list_suggestions(&self, path: Option<&str>, pending: bool) -> AResult<Vec<Suggestion>> {
        let path = match path {
            Some(p) => Some(self.find_note(p)?),
            None => None,
        };
        let mut all = self.idx().suggestions(path.as_deref(), pending)?;
        // A pending suggestion whose words are gone can no longer apply.
        for s in all.iter_mut().filter(|s| s.status == "pending") {
            if let Ok(c) = self.vault.read(&s.path)
                && c.matches(&s.old).count() != 1
            {
                s.status = "stale".into();
            }
        }
        Ok(all)
    }

    fn decide_suggestion(
        &self,
        id: i64,
        accept: bool,
        source: &str,
    ) -> AResult<Option<WriteResult>> {
        let s = self
            .idx()
            .suggestion(id)?
            .ok_or_else(|| AppError::NotFound(format!("suggestion {id} not found")))?;
        if s.status != "pending" {
            return Err(AppError::Conflict(format!(
                "suggestion {id} is already {}",
                s.status
            )));
        }
        let res = if accept {
            let r = self
                .edit_note(
                    &s.path,
                    &s.old,
                    &s.new,
                    None,
                    &format!("{} (suggested by {})", source, s.author),
                )
                .map_err(|e| match e {
                    AppError::BadRequest(m) => AppError::Conflict(format!(
                        "the note changed and the suggestion no longer applies: {m}"
                    )),
                    e => e,
                })?;
            Some(r)
        } else {
            None
        };
        self.idx()
            .decide_suggestion(id, if accept { "accepted" } else { "rejected" })?;
        self.emit("suggestions", &s.path, source);
        Ok(res)
    }

    // ------------------------------------------------------------ artifacts

    /// Writes an HTML artifact (a design, a mini app, a report page) into the vault.
    fn write_artifact(&self, path: &str, html: &str, source: &str) -> AResult<String> {
        let mut p = path.trim().to_string();
        if !p.to_lowercase().ends_with(".html") && !p.to_lowercase().ends_with(".htm") {
            p.push_str(".html");
        }
        let p = Vault::clean(&p).map_err(|e| bad(format!("{e:#}")))?;
        if html.len() > MAX_ARTIFACT_BYTES {
            return Err(bad("artifact too large (max 5 MB)"));
        }
        if html.trim().is_empty() {
            return Err(bad("empty artifact"));
        }
        let _w = self.wlock();
        self.vault.write(&p, html.as_bytes())?;
        let m = self
            .vault
            .meta(&p)
            .ok_or_else(|| AppError::Other(anyhow::anyhow!("stat after write")))?;
        {
            let idx = self.idx();
            idx.upsert_file(&p, m.size as i64, m.mtime)?;
            if let Some((dir, _)) = p.rsplit_once('/') {
                idx.add_folder(dir)?;
            }
            idx.log_activity(source, "artifact", &p, None, None)?;
        }
        self.emit("file", &p, source);
        Ok(p)
    }

    // ------------------------------------------------------------ shares

    fn create_share(&self, path: &str, days: Option<i64>) -> AResult<Share> {
        let path = self.find_note(path)?;
        let mut b = [0u8; 18];
        getrandom::fill(&mut b).map_err(|e| AppError::Other(anyhow::anyhow!("rng: {e}")))?;
        let token = hex::encode(b);
        let expires = days
            .filter(|d| *d > 0)
            .map(|d| crab_core::index::now_ms() + d.min(3650) * 86_400_000);
        let idx = self.idx();
        idx.add_share(&token, &path, expires)?;
        Ok(idx
            .shares(Some(&path))?
            .into_iter()
            .find(|s| s.token == token)
            .expect("just added"))
    }

    fn shares(&self, path: Option<&str>) -> AResult<Vec<Share>> {
        let path = match path {
            Some(p) => Some(self.find_note(p)?),
            None => None,
        };
        Ok(self.idx().shares(path.as_deref())?)
    }

    fn delete_share(&self, token: &str) -> AResult<()> {
        if !self.idx().delete_share(token)? {
            return Err(AppError::NotFound("share not found".into()));
        }
        Ok(())
    }

    /// (path, title, rendered html) for a public share link.
    fn shared_note(&self, token: &str) -> AResult<(String, String, String)> {
        if token.len() != 36 || !token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AppError::NotFound("not found".into()));
        }
        let path = self
            .idx()
            .open_share(token)?
            .ok_or_else(|| AppError::NotFound("not found".into()))?;
        let n = self.read_note(&path)?;
        let html = self.render(&path, &n.content)?;
        Ok((path, n.title, html))
    }

    /// Extra per-note data for the editor: comment counts, pending suggestions.
    fn doc_meta(&self, path: &str) -> AResult<Value> {
        let path = self.find_note(path)?;
        let idx = self.idx();
        let comments = idx
            .comments(&path, false)?
            .iter()
            .filter(|c| c.parent.is_none())
            .count();
        let suggestions = idx.suggestions(Some(&path), true)?.len();
        let shares = idx.shares(Some(&path))?.len();
        Ok(json!({"comments": comments, "suggestions": suggestions, "shares": shares}))
    }
}

fn is_list_continuation(before: &[String], next: &str) -> bool {
    let is_item = |s: &str| {
        let t = s.trim_start();
        t.starts_with("- ")
            || t.starts_with("* ")
            || t.starts_with("+ ")
            || t.split_once(". ")
                .is_some_and(|(n, _)| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty())
    };
    before.last().is_some_and(|l| is_item(l)) && is_item(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crab_core::app::Settings;

    fn app() -> (tempfile::TempDir, App) {
        let d = tempfile::tempdir().unwrap();
        let a = App::open_with_db(
            d.path(),
            None,
            "index.db",
            Settings::default(),
            Some(std::sync::Arc::new(crate::collab::CollabHook)),
        )
        .unwrap();
        (d, a)
    }

    const DOC: &str = "---\ntags: [x]\n---\n# Title\n\nintro\n\n## Plan\n\n- one\n- two\n\n### Sub\n\nsub text\n\n## Notes\n\n```\n## not a heading\n```\nend\n";

    #[test]
    fn sections() {
        let (_d, a) = app();
        a.write_note("D.md", DOC, None, "t").unwrap();
        a.edit_section("D", "plan", "append", "- three", None, "t")
            .unwrap();
        let c = a.vault.read("D.md").unwrap();
        assert!(c.contains("- two\n- three\n\n### Sub"), "{c}");
        a.edit_section("D", "Sub", "replace", "new sub", None, "t")
            .unwrap();
        let c = a.vault.read("D.md").unwrap();
        assert!(c.contains("### Sub\n\nnew sub\n\n## Notes"), "{c}");
        a.edit_section("D", "Notes", "append", "last", None, "t")
            .unwrap();
        let c = a.vault.read("D.md").unwrap();
        assert!(c.ends_with("```\nend\n\nlast\n"), "{c:?}");
        a.edit_section("D", "Plan", "delete", "", None, "t")
            .unwrap();
        let c = a.vault.read("D.md").unwrap();
        assert!(
            !c.contains("Plan") && !c.contains("Sub") && c.contains("intro\n\n## Notes"),
            "{c}"
        );
        assert!(
            a.edit_section("D", "not a heading", "append", "x", None, "t")
                .is_err()
        );
        a.edit_section("D", "Notes", "insert_after", "## After\n\nhi", None, "t")
            .unwrap();
        let c = a.vault.read("D.md").unwrap();
        assert!(c.ends_with("last\n\n## After\n\nhi\n"), "{c:?}");
        assert!(
            a.edit_section("D", "Title", "prepend", "first", Some("bad"), "t")
                .is_err()
        );
    }

    #[test]
    fn suggestions_and_comments() {
        let (_d, a) = app();
        a.write_note("S.md", "# S\n\nthe quick fox\n", None, "t")
            .unwrap();
        let s = a.suggest("S", "quick", "slow", "tone", "mcp:x").unwrap();
        assert!(a.suggest("S", "missing", "x", "", "mcp:x").is_err());
        a.decide_suggestion(s.id, true, "web").unwrap();
        assert!(a.vault.read("S.md").unwrap().contains("slow fox"));
        assert!(a.decide_suggestion(s.id, true, "web").is_err());
        let s2 = a.suggest("S", "fox", "dog", "", "mcp:x").unwrap();
        a.write_note("S.md", "# S\n\nchanged\n", None, "t").unwrap();
        assert_eq!(
            a.list_suggestions(Some("S"), true).unwrap()[0].status,
            "stale"
        );
        assert!(a.decide_suggestion(s2.id, true, "web").is_err());
        let c = DocsExt::add_comment(&a, "S", None, "changed", "", "", "why?", "web").unwrap();
        assert!(DocsExt::add_comment(&a, "S", None, "nope", "", "", "x", "web").is_err());
        let r = DocsExt::add_comment(&a, "", Some(c.id), "", "", "", "because", "mcp:x").unwrap();
        assert_eq!(r.parent, Some(c.id));
        a.resolve_comment(r.id, true, "web").unwrap();
        assert!(a.list_comments("S", false).unwrap().is_empty());
        a.rename_note("S.md", "T.md", "web").unwrap();
        assert_eq!(a.list_comments("T", true).unwrap().len(), 2);
    }

    #[test]
    fn tables_and_artifacts() {
        let (_d, a) = app();
        a.create_table(
            "V.md",
            Some("videos"),
            &json!([{"name":"Video"},{"name":"Durum","type":"select","options":["Fikir","Yayında"]}]),
            &json!([{"Video":"SCP-173","Durum":"Fikir"}]),
            None,
            "t",
        )
        .unwrap();
        let (_, _, t) = a.tables("V").unwrap();
        assert_eq!(t[0].rows.len(), 1);
        let (_, t) = a
            .update_table(
                "V",
                Some("videos"),
                &[json!({"op":"set","row":"SCP-173","values":{"Durum":"Yayında"}})],
                None,
                "t",
            )
            .unwrap();
        assert_eq!(t.rows[0][1], "Yayında");
        assert!(
            a.create_table("V.md", Some("videos"), &json!(["A"]), &json!([]), None, "t")
                .is_err()
        );
        let p = a
            .write_artifact("Designs/card", "<h1>hi</h1>", "t")
            .unwrap();
        assert_eq!(p, "Designs/card.html");
        assert!(a.write_artifact("../x", "<p>", "t").is_err());
        let sh = a.create_share("V", None).unwrap();
        assert_eq!(a.shared_note(&sh.token).unwrap().0, "V.md");
        assert!(a.shared_note("00").is_err());
    }
}
