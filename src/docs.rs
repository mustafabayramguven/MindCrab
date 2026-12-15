//! Docs-style features on top of the notes: comment threads, suggested edits,
//! section edits, smart tables, HTML artifacts and share links.

use crate::app::{AResult, App, AppError, WriteResult};
use crate::collab::{Comment, Share, Suggestion};
use crate::note;
use crate::tables::{self, Table};
use crate::vault::Vault;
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

impl App {
    fn note_content(&self, path: &str) -> AResult<(String, String)> {
        let path = self.find_note(path)?;
        let content = self.vault.read(&path)?;
        Ok((path, content))
    }

    // ------------------------------------------------------------ sections

    /// Edits the section under a heading: replace its body, append/prepend to it,
    /// insert a new section after it, or delete it (heading included).
    pub fn edit_section(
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
            && crate::index::hash(&content) != h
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

    pub fn tables(&self, path: &str) -> AResult<(String, String, Vec<Table>)> {
        let (path, content) = self.note_content(path)?;
        let t = tables::find(&content);
        Ok((path, crate::index::hash(&content), t))
    }

    pub fn update_table(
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
            && crate::index::hash(&content) != h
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
    pub fn create_table(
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

    pub fn list_comments(&self, path: &str, resolved: bool) -> AResult<Vec<Comment>> {
        let path = self.find_note(path)?;
        Ok(self.idx().comments(&path, resolved)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_comment(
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
                let (path, content) = self.note_content(path)?;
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

    fn comment_path(&self, id: i64) -> AResult<String> {
        self.idx()
            .comment(id)?
            .map(|c| c.path)
            .ok_or_else(|| AppError::NotFound(format!("comment {id} not found")))
    }

    pub fn edit_comment(&self, id: i64, body: &str, source: &str) -> AResult<()> {
        let path = self.comment_path(id)?;
        if body.trim().is_empty() || body.len() > MAX_COMMENT {
            return Err(bad("bad comment"));
        }
        self.idx().edit_comment(id, body.trim())?;
        self.emit("comments", &path, source);
        Ok(())
    }

    pub fn delete_comment(&self, id: i64, source: &str) -> AResult<()> {
        let path = self.comment_path(id)?;
        self.idx().delete_comment(id)?;
        self.emit("comments", &path, source);
        Ok(())
    }

    pub fn resolve_comment(&self, id: i64, resolved: bool, source: &str) -> AResult<()> {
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

    pub fn react(&self, id: i64, emoji: &str, author: &str) -> AResult<bool> {
        let emoji = emoji.trim();
        if emoji.is_empty() || emoji.chars().count() > 8 {
            return Err(bad("one emoji"));
        }
        let path = self.comment_path(id)?;
        let on = self.idx().toggle_reaction(id, emoji, author)?;
        self.emit("comments", &path, author);
        Ok(on)
    }

    // ------------------------------------------------------------ suggestions

    pub fn suggest(
        &self,
        path: &str,
        old: &str,
        new: &str,
        reason: &str,
        author: &str,
    ) -> AResult<Suggestion> {
        let (path, content) = self.note_content(path)?;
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

    pub fn list_suggestions(&self, path: Option<&str>, pending: bool) -> AResult<Vec<Suggestion>> {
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

    pub fn decide_suggestion(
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
    pub fn write_artifact(&self, path: &str, html: &str, source: &str) -> AResult<String> {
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

    pub fn create_share(&self, path: &str, days: Option<i64>) -> AResult<Share> {
        let path = self.find_note(path)?;
        let mut b = [0u8; 18];
        getrandom::fill(&mut b).map_err(|e| AppError::Other(anyhow::anyhow!("rng: {e}")))?;
        let token = hex::encode(b);
        let expires = days
            .filter(|d| *d > 0)
            .map(|d| crate::index::now_ms() + d.min(3650) * 86_400_000);
        let idx = self.idx();
        idx.add_share(&token, &path, expires)?;
        Ok(idx
            .shares(Some(&path))?
            .into_iter()
            .find(|s| s.token == token)
            .expect("just added"))
    }

    pub fn shares(&self, path: Option<&str>) -> AResult<Vec<Share>> {
        let path = match path {
            Some(p) => Some(self.find_note(p)?),
            None => None,
        };
        Ok(self.idx().shares(path.as_deref())?)
    }

    pub fn delete_share(&self, token: &str) -> AResult<()> {
        if !self.idx().delete_share(token)? {
            return Err(AppError::NotFound("share not found".into()));
        }
        Ok(())
    }

    /// (path, title, rendered html) for a public share link.
    pub fn shared_note(&self, token: &str) -> AResult<(String, String, String)> {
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
    pub fn doc_meta(&self, path: &str) -> AResult<Value> {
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

/// Returned by the `formatting_guide` MCP tool.
pub const FORMATTING_GUIDE: &str = r#"# MindCrab formatting

Notes are plain Markdown files (Obsidian compatible). On top of that (see writing_guide for when to use which):

## Smart tables
A pipe table with a schema comment right above it. Prefer create_table / update_table over editing it by hand.
<!-- mindcrab-table {"id":"videos","columns":{"Status":{"type":"select","options":[{"name":"Idea","color":"gray"},{"name":"Published","color":"green"}]},"Done":{"type":"checkbox"},"Date":{"type":"date"},"Score":{"type":"rating","max":5}}} -->
| Video | Status | Done | Date | Score |
| --- | --- | --- | --- | --- |
| SCP-173 | Published | [x] | 2026-12-01 | 4 |
Types: text, number, select, multi (comma separated), checkbox ([x]/[ ]), date (YYYY-MM-DD), rating (number), url, person ([[Name]]).
Colors: gray blue green yellow orange red purple pink teal brown.

## Charts
```chart
type: bar            # bar | line | area | pie | donut
title: Views per video
table: videos        # a smart table of this note (id or position), or [[Other note]]#id
x: Video
y: Views             # one or more columns, comma separated; or "count" (rows per x value)
```
Inline data instead of a table: put CSV after a line with ---
```chart
type: line
x: Day
y: Weight
---
Day, Weight
Mon, 70.2
Tue, 70.0
```

## HTML designs and live blocks
- write_artifact saves a full HTML page; embed it with ![[Designs/Card.html]] or ![[Designs/Card.html|600]] (height). It runs sandboxed.
- A ```html fenced block renders live in the note (also sandboxed).
- ![](https://www.youtube.com/watch?v=…) embeds a video; ```embed + a URL embeds any https page.

## Callouts, toggles, footnotes
> [!note] Title        (types: note tip info success question warning danger bug example quote)
> Text.
> [!faq]- Folded by default   (+ = open, - = folded)
<details><summary>Toggle title</summary>

Hidden text.
</details>
Footnotes: text[^1] … [^1]: The note.

## Chips
- Date: @2026-12-15 (opens that day's journal), @today is NOT expanded — write the date.
- Person / page mention: @[[Ayşe]]
- Tags #like-this, links [[Note]], [[Note#Heading]], embeds ![[Note]].

## Diagrams and math
```mermaid … ```, $inline$ and $$block$$ KaTeX.
"#;

/// Returned by the `writing_guide` MCP tool: how to decide *what* to write and *how*,
/// the way a careful editor works in a shared document.
pub const WRITING_GUIDE: &str = r#"# How to write in MindCrab

You are editing the user's own notebook. Leave it better organised than you found it, change as
little as the task needs, and never make the user clean up after you. Decide in this order.

## 1. Where does it go?
- Search first (search_notes). If a note on the subject exists, add to it; a second note on the same
  thing is the most common mistake.
- One durable fact about the user (a preference, a decision, a name) → `remember`, not a new note.
- What happened or was decided today → `daily_note` with `append`.
- Something the user will come back to (a project, a plan, a list they keep up) → its own note, named
  the way the user would search for it, in the folder where its siblings live.
- A note that grows several big parts → keep the overview in `Plan.md` and put each part in
  `Plan/<Part>.md`: the app shows them as tabs of `Plan`.
- Link instead of repeating: [[Existing note]] (check it exists), [[Note#Heading]] for one part.
- A page that must be looked at (a design, mockup, mini app, visual report) → `write_artifact`
  with `embed_in`, not a description of it.

## 2. How big a change?
Pick the smallest tool that does the job:
1. `update_table` for data in a smart table — never rewrite the table as text.
2. `edit_section` to add to, replace or remove one section.
3. `edit_note` for a sentence or a few words (`append_to_note` for the end of the note).
4. `write_note` only for a new note, or a full rewrite the user asked for — with `expected_hash`.
Read the note (read_note) before changing it and pass `expected_hash`. If the note changed meanwhile,
read it again; don't overwrite.

## 3. Change it, suggest it, or ask?
- The user asked you to do it, or it is your own text, or a fact is plainly out of date → change it.
- The text is the user's own careful writing (an essay, a letter, a homework, a script), or they
  asked for review, feedback or "suggestions" → `suggest_edit`, one suggestion per real change,
  each with a short reason. Don't suggest pure taste changes.
- You're unsure what they meant, or you have a question or a remark about specific words →
  `add_comment` with the exact `quote`. A comment is better than a guess written into their text.
- Start by reading open comments (list_comments) on a note you work on: they are often instructions
  for you. Do what they ask, reply under the thread (add_comment with reply_to) saying what you did,
  then `resolve_comment`. Don't resolve threads you didn't act on.

## 4. Which block fits the content?
Use the plainest form that works; reach for a richer block only when it earns its place.
- Paragraphs for explanation and reasoning. Keep them short; one idea each.
- A bulleted list for parallel items the reader will scan; numbered only when order matters.
- A to-do (`- [ ] task 📅 2026-12-20`) for actions the user has to take — not for facts.
- A **smart table** (create_table) when several items share the same attributes and will be
  updated over time: videos and their status, applications, readings, workouts, inventory.
  Rules of thumb: 3+ items × 2+ attributes. First column = the item's name.
  Column types: status → `select` (options in workflow order; colours by meaning: gray = not
  started, blue/yellow = in progress, green = done, red = blocked); several labels → `multi`;
  yes/no → `checkbox`; deadlines → `date`; amounts → `number`; quality → `rating`; links → `url`;
  owners → `person`. Give the table a short `id`.
  A two-column "term → explanation" list is not a table; use a list.
- A **chart** only when the shape of the numbers says something: `bar` to compare categories,
  `line`/`area` for change over time, `pie`/`donut` for shares of one whole (2–6 slices).
  Draw it from the smart table (`table: id`) so it stays current; inline CSV only for one-off data.
  Not for fewer than 3 data points — write the numbers in a sentence instead.
- A **callout** for what must not be missed: `[!warning]` risks, `[!danger]` safety, `[!tip]`
  advice, `[!info]` context, `[!success]` results, `[!question]` open questions. One or two per note,
  never stacked. A folded callout (`> [!note]- Details`) hides long reference material.
- A **mermaid** diagram for a process, flow or structure that words make hard to follow.
- `$math$` for formulas, a ```code block for code, commands and anything to copy exactly.
- **HTML** (write_artifact / ```html) for visuals and interaction Markdown can't express —
  not for text that a heading and a list would carry.
- Dates as chips `@2026-12-15` (absolute dates, never "next Friday"); people as `@[[Name]]`.

## 5. Shape of a note
- `# Title` once at the top (the note's name); `##` for sections, `###` only when needed.
- Lead with what the reader needs most (the answer, the status, the next step); details after.
- Frontmatter for structured facts you may query later (status, due, tags) — not for prose.
- Bold a few key words at most; no decorative emoji in headings unless the note already uses them.
- Write in the user's language and match the note's existing style, terms and spelling (keep the
  user's own made-up words exactly as they write them).
- Never invent facts, numbers or sources; link sources you used.

## 6. Never
- Store secrets (passwords, keys, card or ID numbers).
- Delete or rewrite the user's text without being asked; move it to the trash only on request.
- Touch notes you weren't asked about "while you're there".
- Paste the whole note back in chat. Say in a line or two what you changed and where
  (note path, section), and mention open suggestions or comments the user should look at.

## Examples
- "Track my Shorts videos" → note `Shorts/Videos.md` with a smart table `videos`
  (Video, Status select Idea→Filming→Editing→Published, Platform multi, Date date, Views number)
  and a bar chart of views from it. Later "SCP-096 is published" → `update_table` set one cell.
- "Meeting notes from today" → `## Decisions`, `## Action items` with to-dos and dates, owners as
  @[[Name]]; a log line in today's daily note linking to it.
- "Check my essay" → a few `suggest_edit`s with reasons plus `add_comment`s for bigger questions;
  no direct edits.
- "Make a landing page for the channel" → `write_artifact` `Designs/Landing.html`, embedded in the
  channel's note.
- A comment says "add sources here" → add them with `edit_section`, reply "Added 3 sources", resolve.
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Settings;

    fn app() -> (tempfile::TempDir, App) {
        let d = tempfile::tempdir().unwrap();
        let a = App::open(d.path(), None, Settings::default()).unwrap();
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
        let c = a
            .add_comment("S", None, "changed", "", "", "why?", "web")
            .unwrap();
        assert!(
            a.add_comment("S", None, "nope", "", "", "x", "web")
                .is_err()
        );
        let r = a
            .add_comment("", Some(c.id), "", "", "", "because", "mcp:x")
            .unwrap();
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
