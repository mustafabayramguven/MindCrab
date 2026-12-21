//! Task extraction, compatible with the Obsidian Tasks plugin syntax:
//! `- [ ] Pay rent 📅 2026-12-01 ⏳ 2026-11-28 ⏫` / `- [x] done ✅ 2026-11-21`.
//! Also accepts `due:2026-12-01` and dataview-style `[due:: 2026-12-01]`.
//!
//! Ported from the server's `src/tasks.rs`; keep the two in step so lines are written
//! the same way on both sides.
//!
//! Calendar additions (see `docs/calendar-tasks.md`):
//! a leading time range (`09:00 - 10:30 Text`, else the first time in the text) and
//! subtasks by indentation.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    /// 1-based line number in the full file (frontmatter included).
    pub line: usize,
    /// Task text without the checkbox, without date/priority markers and without the
    /// leading time range.
    pub text: String,
    /// The full original line (used to verify edits).
    pub raw: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub done_date: Option<String>,
    /// 3 highest … 0 none … -1 low
    pub priority: i32,
    /// Start time `HH:MM`.
    pub time: Option<String>,
    /// End time `HH:MM` (only from a leading time range).
    pub end: Option<String>,
    /// 1-based line of the parent task (subtasks by indentation).
    pub parent: Option<usize>,
    /// Recurrence rule without the 🔁, e.g. `every week on Monday`.
    #[serde(default)]
    pub recur: Option<String>,
}

static TASK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+\[([ xX/-])\]\s+(.*)$").unwrap());
/// Any list item (task or not), for the subtask stack.
static ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([ \t]*)(?:[-*+]|\d+[.)])(?:[ \t]|$)").unwrap());
/// A list item without a checkbox: indent + marker + space, then the body.
static PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*(?:[-*+]|\d+[.)])\s+)(\S.*)$").unwrap());
/// The parts of a task line: indent + marker + space, checkbox mark, body.
static PARTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*(?:[-*+]|\d+[.)])\s+)\[([ xX/-])\]\s*(.*)$").unwrap());
static DATE: &str = r"(\d{4}-\d{2}-\d{2})";
/// `<emoji/key> date` or dataview `[key:: date]`. Only the dataview form consumes a
/// closing `]`, so a following `]]` of a wikilink is left alone. The date is in
/// group 1 or 2 (see [`date_of`]).
fn marker(prefixes: &str, dataview: &str) -> Regex {
    Regex::new(&format!(
        r"(?:{prefixes})\s*{DATE}|\[{dataview}::\s*{DATE}\s*\]?"
    ))
    .unwrap()
}
static DUE: LazyLock<Regex> = LazyLock::new(|| marker(r"📅|🗓️?|\bdue:", "due"));
static SCHED: LazyLock<Regex> = LazyLock::new(|| marker(r"⏳|\bscheduled:", "scheduled"));
static DONE: LazyLock<Regex> = LazyLock::new(|| marker(r"✅|\bdone:", "completion"));
static START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?:🛫|➕)\s*{DATE}")).unwrap());
/// Recurrence rule like Obsidian Tasks: `🔁 every week on Monday, when done`.
/// Limited to the rule's own characters so text, tags or links after it survive.
static RECUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"🔁[a-zA-Z0-9, !]*").unwrap());
const PRIORITY_MARKS: [char; 5] = ['🔺', '⏫', '🔼', '🔽', '⏬'];

fn date_of(re: &Regex, s: &str) -> Option<String> {
    let c = re.captures(s)?;
    c.get(1)
        .or_else(|| c.get(2))
        .map(|m| m.as_str().to_string())
}

fn priority_of(body: &str) -> i32 {
    if body.contains('🔺') {
        3
    } else if body.contains('⏫') {
        2
    } else if body.contains('🔼') {
        1
    } else if body.contains('🔽') || body.contains('⏬') {
        -1
    } else {
        0
    }
}

/// The body without date, recurrence and priority markers, whitespace collapsed.
fn strip_markers(body: &str) -> String {
    let mut text = body.to_string();
    for re in [&*DUE, &*SCHED, &*DONE, &*START, &*RECUR] {
        text = re.replace_all(&text, "").into_owned();
    }
    text.replace(PRIORITY_MARKS, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A time (`9:00`, `09:00`, `18.00`) starting at byte `i` of `s`, normalized to
/// `HH:MM`, and the byte index after it. Never part of a longer number, a date
/// (`18.12.2026`) or a version (`v1.25`).
fn time_at(s: &str, i: usize) -> Option<(String, usize)> {
    if let Some(prev) = s[..i].chars().next_back()
        && (prev.is_alphanumeric() || matches!(prev, '.' | ':' | '/' | '×' | '_'))
    {
        return None;
    }
    let b = s.as_bytes();
    let mut j = i;
    while j < b.len() && j - i < 3 && b[j].is_ascii_digit() {
        j += 1;
    }
    let hl = j - i;
    if !(1..=2).contains(&hl) || j >= b.len() || !matches!(b[j], b':' | b'.') {
        return None;
    }
    let m = j + 1;
    if m + 2 > b.len() || !b[m].is_ascii_digit() || !b[m + 1].is_ascii_digit() {
        return None;
    }
    let after = m + 2;
    if let Some(&c) = b.get(after) {
        if c.is_ascii_digit() {
            return None;
        }
        if matches!(c, b'.' | b':' | b',') && b.get(after + 1).is_some_and(u8::is_ascii_digit) {
            return None;
        }
    }
    let hh: u32 = s[i..j].parse().ok()?;
    let mm: u32 = s[m..after].parse().ok()?;
    if hh > 23 || mm > 59 {
        return None;
    }
    Some((format!("{hh:02}:{mm:02}"), after))
}

/// A leading `HH:MM[ - HH:MM]` followed by whitespace or the end:
/// (start, end, byte index where the rest begins).
fn leading_range(s: &str) -> Option<(String, Option<String>, usize)> {
    let (start, mut k) = time_at(s, 0)?;
    let mut end = None;
    let rest = &s[k..];
    let trimmed = rest.trim_start();
    if let Some(dash) = trimmed
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '–' | '—'))
    {
        let off = k + (rest.len() - trimmed.len()) + dash.len_utf8();
        let after_dash = &s[off..];
        let ws = after_dash.len() - after_dash.trim_start().len();
        if let Some((e, k2)) = time_at(s, off + ws) {
            end = Some(e);
            k = k2;
        }
    }
    match s[k..].chars().next() {
        None => Some((start, end, k)),
        Some(c) if c.is_whitespace() => Some((start, end, k)),
        _ => None,
    }
}

/// The first time anywhere in `s`.
fn first_time(s: &str) -> Option<String> {
    s.char_indices()
        .filter(|(_, c)| c.is_ascii_digit())
        .find_map(|(i, _)| time_at(s, i).map(|(t, _)| t))
}

/// (start, end, text without the leading range) of a marker-free text.
fn split_time(text: &str) -> (Option<String>, Option<String>, String) {
    match leading_range(text) {
        Some((s, e, k)) => (Some(s), e, text[k..].trim().to_string()),
        None => (first_time(text), None, text.to_string()),
    }
}

/// Indentation width (a tab counts as 4 spaces).
fn indent_width(ws: &str) -> usize {
    ws.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// The indentation of a list item line, or `None` when the line is no list item.
fn item_indent(line: &str) -> Option<usize> {
    ITEM.captures(line).map(|c| indent_width(&c[1]))
}

/// Lines taken by a closed frontmatter block at the top (0 when there is none or it
/// is unclosed), like the server's `note::split_frontmatter`.
fn frontmatter_lines(content: &str) -> usize {
    let text = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut lines = text.lines();
    if lines.next().map(|l| l.trim_end_matches([' ', '\t', '\r'])) != Some("---") {
        return 0;
    }
    for (i, l) in lines.enumerate() {
        let l = l.trim_end_matches([' ', '\t', '\r']);
        if l == "---" || l == "..." {
            return i + 2;
        }
    }
    0
}

pub fn parse(content: &str) -> Vec<Task> {
    let mut out: Vec<Task> = Vec::new();
    let mut fence = false;
    // Subtask stack: (indent, 1-based line, index in `out` when it is a task).
    let mut stack: Vec<(usize, usize, Option<usize>)> = Vec::new();
    // Frontmatter only when it is closed; an unclosed `---` must not hide every task.
    let skip = frontmatter_lines(content);
    for (i, line) in content.lines().enumerate().skip(skip) {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            stack.clear();
            continue;
        }
        if fence {
            continue;
        }
        if t.is_empty() {
            continue;
        }
        let Some(indent) = item_indent(line) else {
            stack.clear();
            continue;
        };
        while stack.last().is_some_and(|s| s.0 >= indent) {
            stack.pop();
        }
        let parent = stack.iter().rev().find_map(|s| s.2.map(|_| s.1));
        // A plain list item right under a task counts as an open subtask, so a list
        // like `- [ ] Antrenman` + `  - Squat 4×5` can be ticked item by item.
        let under_task = stack.last().is_some_and(|s| s.2.is_some());
        let found = TASK
            .captures(line)
            .map(|c| (c[1].to_string(), c[2].to_string()))
            .or_else(|| {
                (under_task && is_plain(line)).then(|| {
                    (
                        " ".to_string(),
                        PLAIN.captures(line).unwrap()[2].to_string(),
                    )
                })
            });
        let task = found.and_then(|(mark, body)| {
            // An empty checkbox (e.g. a template placeholder `- [ ] `) is not a task.
            if body.trim().is_empty() {
                return None;
            }
            let grab = |re: &Regex| date_of(re, &body);
            let (time, end, text) = split_time(&strip_markers(&body));
            Some(Task {
                line: i + 1,
                done: matches!(mark.as_str(), "x" | "X" | "-"),
                due: grab(&DUE),
                scheduled: grab(&SCHED),
                done_date: grab(&DONE),
                priority: priority_of(&body),
                time,
                end,
                parent,
                text,
                raw: line.to_string(),
                recur: RECUR
                    .find(&body)
                    .map(|m| m.as_str().trim_start_matches('🔁').trim().to_string())
                    .filter(|r| !r.is_empty()),
            })
        });
        let idx = task.map(|t| {
            out.push(t);
            out.len() - 1
        });
        stack.push((indent, i + 1, idx));
    }
    out
}

/// A list item with no checkbox (`- Squat 4×5`), which [`parse`] takes as a subtask
/// when it sits right under a task.
pub fn is_plain(line: &str) -> bool {
    let l = line.trim_end_matches('\r');
    PLAIN.is_match(l) && !PARTS.is_match(l) && !TASK.is_match(l)
}

/// The same item with an open checkbox: `- Squat` → `- [ ] Squat`. Other lines as is.
pub fn with_checkbox(line: &str) -> String {
    let cr = if line.ends_with('\r') { "\r" } else { "" };
    let l = line.trim_end_matches('\r');
    match PLAIN.captures(l).filter(|_| is_plain(l)) {
        Some(c) => format!("{}[ ] {}{cr}", &c[1], &c[2]),
        None => line.to_string(),
    }
}

/// Like [`locate`], but a plain item there is given its checkbox first.
fn locate_task(content: &str, line: usize, raw: &str) -> Option<(Vec<String>, usize)> {
    let (mut lines, idx) = locate(content, line, raw)?;
    lines[idx] = with_checkbox(&lines[idx]);
    Some((lines, idx))
}

/// Splits `content` into lines keeping a trailing `\r` on each, and returns the
/// index of `line` (1-based) if it still equals `raw`.
fn locate(content: &str, line: usize, raw: &str) -> Option<(Vec<String>, usize)> {
    let lines: Vec<String> = content.split('\n').map(str::to_string).collect();
    let idx = line.checked_sub(1)?;
    let cur = lines.get(idx)?.trim_end_matches('\r');
    (cur == raw.trim_end_matches('\r')).then_some((lines, idx))
}

/// Finds a task again: `line` when it still equals `raw`, else the same line elsewhere
/// (lines moved), else the task with the same text nearest to `line`.
pub fn relocate(content: &str, line: usize, raw: &str, text: &str) -> Option<(usize, String)> {
    let raw = raw.trim_end_matches('\r');
    let all = parse(content);
    if let Some(t) = all
        .iter()
        .find(|t| t.line == line && t.raw.trim_end_matches('\r') == raw)
    {
        return Some((t.line, t.raw.clone()));
    }
    let near = |v: Vec<&Task>| {
        v.into_iter()
            .min_by_key(|t| t.line.abs_diff(line))
            .map(|t| (t.line, t.raw.clone()))
    };
    near(
        all.iter()
            .filter(|t| t.raw.trim_end_matches('\r') == raw)
            .collect(),
    )
    .or_else(|| {
        near(
            all.iter()
                .filter(|t| !text.is_empty() && t.text == text)
                .collect(),
        )
    })
}

/// Toggles the task on `line` (1-based) if that line still equals `raw`.
/// Adds/removes a `✅ date` stamp like the Tasks plugin. Returns the new content.
pub fn toggle(content: &str, line: usize, raw: &str, today: &str) -> Option<String> {
    let (mut lines, idx) = locate_task(content, line, raw)?;
    let cur = lines[idx].trim_end_matches('\r').to_string();
    let c = TASK.captures(&cur)?;
    let mark = c.get(1)?;
    let done = matches!(mark.as_str(), "x" | "X" | "-");
    let mut new = format!(
        "{}{}{}",
        &cur[..mark.start()],
        if done { " " } else { "x" },
        &cur[mark.end()..]
    );
    if done {
        new = DONE.replace_all(&new, "").trim_end().to_string();
    } else if !DONE.is_match(&new) {
        new = format!("{} ✅ {today}", new.trim_end());
    }
    let cr = if lines[idx].ends_with('\r') { "\r" } else { "" };
    lines[idx] = format!("{new}{cr}");
    Some(lines.join("\n"))
}

/// A change to one task. `None` keeps a part; `Some("")` removes it.
#[derive(Debug, Default, Clone)]
pub struct Edit {
    pub text: Option<String>,
    pub due: Option<String>,
    /// Start time `HH:MM`.
    pub start: Option<String>,
    /// End time `HH:MM`.
    pub end: Option<String>,
    /// 3 🔺, 2 ⏫, 1 🔼, 0 none, -1 🔽, -2 ⏬.
    pub priority: Option<i32>,
    pub done: Option<bool>,
}

fn priority_mark(p: i32) -> &'static str {
    match p {
        3.. => "🔺",
        2 => "⏫",
        1 => "🔼",
        0 => "",
        -1 => "🔽",
        _ => "⏬",
    }
}

/// The first match of `re` in `body` as written, unless `new` replaces it.
fn keep_or(re: &Regex, body: &str, new: Option<&str>, emoji: &str) -> Option<String> {
    match new {
        Some("") => None,
        Some(d) => Some(format!("{emoji} {d}")),
        None => re.find(body).map(|m| m.as_str().trim().to_string()),
    }
}

/// Builds a task line in the writing order of the spec:
/// `<prefix>[<mark>] [HH:MM[ - HH:MM] ]<text>[ ⏳][ 🛫][ 🔁][ prio][ 📅][ ✅]`.
fn build(
    prefix: &str,
    mark: &str,
    start: Option<&str>,
    end: Option<&str>,
    text: &str,
    markers: &[Option<String>],
) -> String {
    let mut s = format!("{prefix}[{mark}] ");
    if let Some(st) = start {
        s.push_str(st);
        if let Some(e) = end {
            s.push_str(" - ");
            s.push_str(e);
        }
        s.push(' ');
    }
    s.push_str(text);
    for m in markers.iter().flatten().filter(|m| !m.is_empty()) {
        s.push(' ');
        s.push_str(m);
    }
    s
}

/// A new task line (without indentation) in the spec's writing order.
pub fn new_line(
    text: &str,
    due: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
    priority: i32,
) -> String {
    build(
        "- ",
        " ",
        start,
        start.and(end),
        text,
        &[
            Some(priority_mark(priority).to_string()),
            due.map(|d| format!("📅 {d}")),
        ],
    )
}

/// Rewrites the task on `line` if it still equals `raw`. Returns the new content, or
/// `None` when the line changed or is no task.
pub fn edit(content: &str, line: usize, raw: &str, e: &Edit, today: &str) -> Option<String> {
    let (mut lines, idx) = locate_task(content, line, raw)?;
    let cur = lines[idx].trim_end_matches('\r').to_string();
    let c = PARTS.captures(&cur)?;
    let prefix = c[1].to_string();
    let body = c[3].to_string();
    let clean = strip_markers(&body);
    let (old_start, old_end, old_text) = match leading_range(&clean) {
        Some((s, e, k)) => (Some(s), e, clean[k..].trim().to_string()),
        None => (None, None, clean),
    };
    let text = match &e.text {
        Some(t) => t.split_whitespace().collect::<Vec<_>>().join(" "),
        None => old_text,
    };
    let start = match e.start.as_deref() {
        Some("") => None,
        Some(s) => Some(s.to_string()),
        None => old_start,
    };
    let end = match e.end.as_deref() {
        Some("") => None,
        Some(s) => Some(s.to_string()),
        None => old_end,
    }
    .filter(|_| start.is_some());
    let mark = match e.done {
        Some(true) => "x".to_string(),
        Some(false) => " ".to_string(),
        None => c[2].to_string(),
    };
    let prio = match e.priority {
        Some(p) => Some(priority_mark(p).to_string()),
        None => body
            .chars()
            .find(|ch| PRIORITY_MARKS.contains(ch))
            .map(String::from),
    };
    let done_date = match e.done {
        Some(true) => keep_or(&DONE, &body, None, "✅").or_else(|| Some(format!("✅ {today}"))),
        Some(false) => None,
        None => keep_or(&DONE, &body, None, "✅"),
    };
    let markers = [
        keep_or(&SCHED, &body, None, "⏳"),
        keep_or(&START, &body, None, "🛫"),
        RECUR.find(&body).map(|m| m.as_str().trim().to_string()),
        prio,
        keep_or(&DUE, &body, e.due.as_deref(), "📅"),
        done_date,
    ];
    let new = build(
        &prefix,
        &mark,
        start.as_deref(),
        end.as_deref(),
        &text,
        &markers,
    );
    let cr = if lines[idx].ends_with('\r') { "\r" } else { "" };
    lines[idx] = format!("{}{cr}", new.trim_end());
    Some(lines.join("\n"))
}

/// The last line index (0-based) of the subtree that starts at `idx`: the following
/// list items indented deeper, with blank lines between them.
fn subtree_end(lines: &[String], idx: usize) -> usize {
    let Some(base) = item_indent(lines[idx].trim_end_matches('\r')) else {
        return idx;
    };
    let mut last = idx;
    for (j, l) in lines.iter().enumerate().skip(idx + 1) {
        let l = l.trim_end_matches('\r');
        if l.trim().is_empty() {
            continue;
        }
        match item_indent(l) {
            Some(n) if n > base => last = j,
            _ => break,
        }
    }
    last
}

/// Inserts `- [ ] body` as a subtask of the task on `line` (if it still equals
/// `raw`), after the parent's last descendant, one level deeper. Returns the new
/// content and the new task's 1-based line.
pub fn insert_subtask(
    content: &str,
    line: usize,
    raw: &str,
    body: &str,
) -> Option<(String, usize)> {
    let (mut lines, idx) = locate(content, line, raw)?;
    let cur = lines[idx].trim_end_matches('\r').to_string();
    TASK.captures(&cur)?;
    let ws: String = cur
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let step = if ws.contains('\t') { "\t" } else { "    " };
    let at = subtree_end(&lines, idx) + 1;
    let cr = if lines[idx].ends_with('\r') { "\r" } else { "" };
    lines.insert(at, format!("{ws}{step}{}{cr}", body.trim_start()));
    Some((lines.join("\n"), at + 1))
}

/// Removes the task on `line` (if it still equals `raw`), with its subtasks when
/// `subtree` is set.
pub fn delete(content: &str, line: usize, raw: &str, subtree: bool) -> Option<String> {
    let (mut lines, idx) = locate_task(content, line, raw)?;
    TASK.captures(lines[idx].trim_end_matches('\r'))?;
    let end = if subtree {
        subtree_end(&lines, idx)
    } else {
        idx
    };
    lines.drain(idx..=end);
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tasks_plugin_syntax() {
        let c = "---\ntags: [x]\n---\n- [ ] Kira öde 📅 2026-12-01 ⏫\n  - [x] alt görev ✅ 2026-11-20\n```\n- [ ] kod\n```\n* [ ] due:2026-11-30 başka [scheduled:: 2026-11-29]\nnormal satır";
        let t = parse(c);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].line, 4);
        assert_eq!(t[0].text, "Kira öde");
        assert_eq!(t[0].due.as_deref(), Some("2026-12-01"));
        assert_eq!(t[0].priority, 2);
        assert!(t[1].done);
        assert_eq!(t[1].done_date.as_deref(), Some("2026-11-20"));
        assert_eq!(t[2].due.as_deref(), Some("2026-11-30"));
        assert_eq!(t[2].scheduled.as_deref(), Some("2026-11-29"));
        assert_eq!(t[2].text, "başka");
    }

    #[test]
    fn toggles_with_done_stamp() {
        let c = "# T\n- [ ] a 📅 2026-12-01\n- [x] b ✅ 2026-11-01";
        let on = toggle(c, 2, "- [ ] a 📅 2026-12-01", "2026-11-21").unwrap();
        assert_eq!(
            on.lines().nth(1).unwrap(),
            "- [x] a 📅 2026-12-01 ✅ 2026-11-21"
        );
        let off = toggle(c, 3, "- [x] b ✅ 2026-11-01", "2026-11-21").unwrap();
        assert_eq!(off.lines().nth(2).unwrap(), "- [ ] b");
        assert!(toggle(c, 2, "- [ ] changed", "x").is_none());
    }

    #[test]
    fn toggle_keeps_wikilink_brackets() {
        let c = "- [x] review [[Log ✅ 2026-11-20]] ✅ 2026-11-21";
        let off = toggle(c, 1, c, "2026-11-22").unwrap();
        assert_eq!(off, "- [ ] review [[Log ]]");
        let t = parse("- [ ] plan [[Journal/2026-12-01|📅 2026-12-01]]");
        assert_eq!(t[0].due.as_deref(), Some("2026-12-01"));
        assert_eq!(t[0].text, "plan [[Journal/2026-12-01|]]");
    }

    #[test]
    fn unclosed_frontmatter_and_empty_boxes() {
        let t = parse("---\n- [ ] a\n- [ ] b");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].line, 2);
        let t = parse("## Plan\n\n- [ ] \n- [ ]   \n- [x] \n- [ ] real\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].text, "real");
        assert_eq!(t[0].line, 6);
    }

    #[test]
    fn recurrence_keeps_the_rest_of_the_line() {
        let t = parse("- [ ] Water plants 🔁 every week on Monday 📅 2026-12-01 #home [[Garden]]");
        assert_eq!(t[0].text, "Water plants #home [[Garden]]");
        assert_eq!(t[0].due.as_deref(), Some("2026-12-01"));
        let t = parse("- [ ] Pay rent 🔁 every month when done [due:: 2026-12-01] ⏫");
        assert_eq!(t[0].text, "Pay rent");
        assert_eq!(t[0].due.as_deref(), Some("2026-12-01"));
        assert_eq!(t[0].priority, 2);
    }

    fn times(s: &str) -> (Option<String>, Option<String>, String) {
        let t = parse(&format!("- [ ] {s}"));
        (t[0].time.clone(), t[0].end.clone(), t[0].text.clone())
    }
    fn o(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[test]
    fn leading_time_ranges() {
        assert_eq!(
            times("09:00 - 10:30 Takım toplantısı 📅 2026-12-18 ⏫"),
            (o("09:00"), o("10:30"), "Takım toplantısı".into())
        );
        assert_eq!(
            times("9:00-10:30 Koşu"),
            (o("09:00"), o("10:30"), "Koşu".into())
        );
        assert_eq!(
            times("18.00 Deadlift"),
            (o("18:00"), None, "Deadlift".into())
        );
        assert_eq!(
            times("07:15 – 08.00 Kahvaltı"),
            (o("07:15"), o("08:00"), "Kahvaltı".into())
        );
        assert_eq!(
            times("23:59—00:30 Gece"),
            (o("23:59"), o("00:30"), "Gece".into())
        );
        assert_eq!(times("14:00"), (o("14:00"), None, "".into()));
        // Markers before the time do not hide it.
        assert_eq!(
            times("📅 2026-12-18 10:00 Ders"),
            (o("10:00"), None, "Ders".into())
        );
        // Not a valid time: kept as text.
        assert_eq!(times("25:00 Gece"), (None, None, "25:00 Gece".into()));
        assert_eq!(
            times("09:00 - 24:00 Uzun"),
            (o("09:00"), None, "- 24:00 Uzun".into())
        );
    }

    #[test]
    fn first_time_in_text_is_the_fallback() {
        assert_eq!(
            times("Cuma 18 Ara, 18.00: Deadlift"),
            (o("18:00"), None, "Cuma 18 Ara, 18.00: Deadlift".into())
        );
        assert_eq!(
            times("Doktor saat 9:30'da"),
            (o("09:30"), None, "Doktor saat 9:30'da".into())
        );
        assert_eq!(times("10:00Text"), (o("10:00"), None, "10:00Text".into()));
    }

    #[test]
    fn numbers_that_are_not_times() {
        for s in [
            "Sınav 18.12.2026",
            "18.12.2026 sınav",
            "Güncelle v1.25",
            "Squat 3×10",
            "Squat 3x10",
            "Bench 3×10.30 kg",
            "Pi 3.14159",
            "Yıl 2026.12",
            "Saat 12:345",
            "Ölçü 1.5",
            "Oran 12:60",
        ] {
            let (t, e, text) = times(s);
            assert_eq!((t, e), (None, None), "{s}");
            assert_eq!(text, s);
        }
    }

    #[test]
    fn subtasks_by_indentation() {
        let c = "# Plan\n- [ ] Bitirme projesi 📅 2026-12-20\n    - [x] Kaynak taraması ✅ 2026-12-14\n    - [ ] Taslak yazımı\n        - [ ] Giriş bölümü\n\n    - [ ] Sunum\n- [ ] Başka\n";
        let t = parse(c);
        let p: Vec<_> = t.iter().map(|x| (x.line, x.parent)).collect();
        assert_eq!(
            p,
            vec![
                (2, None),
                (3, Some(2)),
                (4, Some(2)),
                (5, Some(4)),
                (7, Some(2)),
                (8, None)
            ]
        );
    }

    #[test]
    fn subtasks_with_tabs_bullets_and_resets() {
        let c = "- [ ] A\n\t- [ ] A1\n\t\t- [ ] A1a\n\t- note\n\t\t- [ ] A2 under a bullet\n## Heading\n    - [ ] orphan\n- [ ] B\nparagraph\n  - [ ] after paragraph\n";
        let t = parse(c);
        let p: Vec<_> = t.iter().map(|x| (x.text.as_str(), x.parent)).collect();
        assert_eq!(
            p,
            vec![
                ("A", None),
                ("A1", Some(1)),
                ("A1a", Some(2)),
                // A plain bullet under a task counts as a subtask too.
                ("note", Some(1)),
                ("A2 under a bullet", Some(4)),
                ("orphan", None),
                ("B", None),
                ("after paragraph", None),
            ]
        );
        // Mixed: a tab equals four spaces.
        let t = parse("- [ ] X\n    - [ ] Y\n\t- [ ] Z\n");
        assert_eq!(t[2].parent, Some(1));
        // Code fences reset the stack and hide their content.
        let t = parse("- [ ] X\n```\n  - [ ] code\n```\n  - [ ] Y\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].parent, None);
    }

    #[test]
    fn edits_keep_markers_and_order() {
        let raw = "  * [ ] Ders çalış 🔁 every week ⏳ 2026-12-01 #okul 📅 2026-12-05 ⏫";
        let c = format!("# x\n{raw}\n");
        let e = Edit {
            start: o("09:00"),
            end: o("10:30"),
            ..Default::default()
        };
        let n = edit(&c, 2, raw, &e, "2026-12-16").unwrap();
        assert_eq!(
            n.lines().nth(1).unwrap(),
            "  * [ ] 09:00 - 10:30 Ders çalış #okul ⏳ 2026-12-01 🔁 every week ⏫ 📅 2026-12-05"
        );
        let raw2 = n.lines().nth(1).unwrap().to_string();
        let e = Edit {
            due: o("2026-12-07"),
            end: o(""),
            priority: Some(0),
            done: Some(true),
            text: o("Ders  çalış\nçok"),
            ..Default::default()
        };
        let n2 = edit(&n, 2, &raw2, &e, "2026-12-16").unwrap();
        assert_eq!(
            n2.lines().nth(1).unwrap(),
            "  * [x] 09:00 Ders çalış çok ⏳ 2026-12-01 🔁 every week 📅 2026-12-07 ✅ 2026-12-16"
        );
        let t = parse(&n2);
        assert_eq!(t[0].time.as_deref(), Some("09:00"));
        assert_eq!(t[0].due.as_deref(), Some("2026-12-07"));
        assert!(t[0].done);
        // Clearing the start drops the end too; reopening drops the done stamp;
        // dataview markers that do not change stay as written.
        let raw3 = "- [x] 08:00 - 09:00 Koş [due:: 2026-12-01] ✅ 2026-12-02";
        let e = Edit {
            start: o(""),
            done: Some(false),
            ..Default::default()
        };
        assert_eq!(
            edit(raw3, 1, raw3, &e, "x").unwrap(),
            "- [ ] Koş [due:: 2026-12-01]"
        );
        assert!(edit(raw3, 1, "- [ ] other", &e, "x").is_none());
        assert!(edit("# h", 1, "# h", &e, "x").is_none());
    }

    #[test]
    fn new_lines_follow_the_writing_order() {
        assert_eq!(
            new_line(
                "Toplantı",
                Some("2026-12-18"),
                Some("09:00"),
                Some("10:30"),
                2
            ),
            "- [ ] 09:00 - 10:30 Toplantı ⏫ 📅 2026-12-18"
        );
        assert_eq!(
            new_line("Süt al", None, None, Some("10:00"), 0),
            "- [ ] Süt al"
        );
    }

    #[test]
    fn subtask_insert_and_delete() {
        let c = "- [ ] Big\n    - [ ] a\n        - [ ] a1\n\n    - [ ] b\n\n- [ ] Next\n";
        let (n, at) = insert_subtask(c, 1, "- [ ] Big", "- [ ] c").unwrap();
        assert_eq!(at, 6);
        assert_eq!(
            n,
            "- [ ] Big\n    - [ ] a\n        - [ ] a1\n\n    - [ ] b\n    - [ ] c\n\n- [ ] Next\n"
        );
        let t = parse(&n);
        assert_eq!(t.iter().find(|x| x.text == "c").unwrap().parent, Some(1));
        let (n, at) = insert_subtask(&n, 2, "    - [ ] a", "- [ ] a2").unwrap();
        assert_eq!(at, 4);
        assert_eq!(n.lines().nth(3).unwrap(), "        - [ ] a2");
        // Tabs stay tabs.
        let (n2, _) = insert_subtask("\t- [ ] T\nx", 1, "\t- [ ] T", "- [ ] u").unwrap();
        assert_eq!(n2, "\t- [ ] T\n\t\t- [ ] u\nx");
        assert!(insert_subtask(c, 1, "- [ ] changed", "- [ ] c").is_none());

        assert_eq!(delete(c, 1, "- [ ] Big", true).unwrap(), "\n- [ ] Next\n");
        assert_eq!(
            delete(c, 2, "    - [ ] a", true).unwrap(),
            "- [ ] Big\n\n    - [ ] b\n\n- [ ] Next\n"
        );
        assert_eq!(
            delete(c, 2, "    - [ ] a", false).unwrap(),
            "- [ ] Big\n        - [ ] a1\n\n    - [ ] b\n\n- [ ] Next\n"
        );
        assert!(delete(c, 4, "", false).is_none());
    }

    #[test]
    fn crlf_lines_survive_edits() {
        let c = "- [ ] a\r\n- [ ] b\r\n";
        let n = edit(
            c,
            1,
            "- [ ] a",
            &Edit {
                start: o("10:00"),
                ..Default::default()
            },
            "x",
        )
        .unwrap();
        assert_eq!(n, "- [ ] 10:00 a\r\n- [ ] b\r\n");
        let (n, _) = insert_subtask(c, 1, "- [ ] a", "- [ ] s").unwrap();
        assert_eq!(n, "- [ ] a\r\n    - [ ] s\r\n- [ ] b\r\n");
    }
    #[test]
    fn plain_items_under_a_task_are_subtasks() {
        let c = "- [ ] Antrenman 📅 2026-12-21\n    - Squat 4×5\n    - Bench 4×6\n        - Çektiğim: 40 kg\n- Bir not\n    - altında\n- [ ] \n";
        let t = parse(c);
        let texts: Vec<_> = t.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Antrenman", "Squat 4×5", "Bench 4×6", "Çektiğim: 40 kg"]
        );
        assert_eq!(t[1].parent, Some(1));
        assert_eq!(t[3].parent, Some(3));
        assert!(t.iter().all(|t| !t.done));
        assert!(is_plain("    - Squat 4×5") && !is_plain("- [ ] Squat") && !is_plain("Squat"));
        assert_eq!(with_checkbox("    - Squat\r"), "    - [ ] Squat\r");

        let ticked = toggle(c, 2, "    - Squat 4×5", "2026-12-21").unwrap();
        assert!(
            ticked.contains("    - [x] Squat 4×5 ✅ 2026-12-21\n"),
            "{ticked}"
        );
        let back = toggle(
            &ticked,
            2,
            "    - [x] Squat 4×5 ✅ 2026-12-21",
            "2026-12-21",
        )
        .unwrap();
        assert!(back.contains("    - [ ] Squat 4×5\n"), "{back}");
        let e = Edit {
            text: Some("Squat 5×5".into()),
            ..Default::default()
        };
        assert!(
            edit(c, 2, "    - Squat 4×5", &e, "2026-12-21")
                .unwrap()
                .contains("    - [ ] Squat 5×5\n")
        );
        assert!(
            !delete(c, 3, "    - Bench 4×6", false)
                .unwrap()
                .contains("Bench")
        );
    }
}
