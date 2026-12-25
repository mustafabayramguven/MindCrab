//! Structured AI memory on top of the plain `Memory/<Topic>.md` notes.
//!
//! A memory record is one bullet line, readable in Obsidian:
//!
//! ```text
//! - Backend is written in Rust — _2026-12-16, claude · decision · key=backend · project=mindcrab_ ^m7f3a2c
//! ```
//!
//! Everything after ` — _` is the stamp: date and writer first, then optional
//! ` · ` fields (kind, `key=`, `project=`, `until=`, `replaces ^id`,
//! `superseded by ^id`). The trailing `^id` is an Obsidian block id, so a record
//! can be linked as `[[Memory/Topic#^m7f3a2c]]`. Lines written by older versions
//! (`- fact — _date, who_`) and hand-written bullets are records too; their id is
//! derived from the path and text. Records under a `## History` / `## Geçmiş`
//! heading are superseded or archived: kept, but not part of normal retrieval.
//!
//! The Markdown stays the source of truth. The `memory` table is derived from it
//! (rebuilt on reindex); `seq` numbers there drive incremental (`since`) reads.

use crate::app::{AResult, App, AppError};
use crate::features::AiView;
use crate::scope::Profile;
use crate::store::StoreExt;
use crab_core::index::Index;
use crab_core::vault::Vault;
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

/// Bump when the derived `memory` rows change shape: they are rebuilt from the notes.
const MEMORY_VERSION: i64 = 2;
/// Removed records remembered for `since` reads; older cursors fall back to a full read.
const MAX_GONE: i64 = 5000;
/// Longest fact `remember` accepts (characters).
pub const MAX_FACT_CHARS: usize = 600;
/// Default history heading for new files.
const HISTORY_HEADING: &str = "## History";

// ---------------------------------------------------------------- kinds

/// (kind, importance). Importance is the base score in retrieval.
pub const KINDS: &[(&str, i32)] = &[
    ("rule", 100),
    ("decision", 95),
    ("correction", 90),
    ("preference", 85),
    ("goal", 85),
    ("project", 80),
    ("wip", 80),
    ("fact", 70),
    ("checkpoint", 50),
    ("temp", 20),
];

/// Kinds that don't age: a user's rule is as valid next year as today.
fn timeless(kind: &str) -> bool {
    matches!(kind, "rule" | "correction" | "preference" | "goal")
}

pub fn importance(kind: &str) -> i32 {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, i)| *i)
        .unwrap_or(70)
}

/// Canonical kind for a user/AI supplied name (English or Turkish), or None.
pub fn parse_kind(s: &str) -> Option<&'static str> {
    let f = fold(s.trim());
    let k = match f.as_str() {
        "rule" | "kural" | "constraint" | "instruction" | "talimat" => "rule",
        "decision" | "karar" => "decision",
        "correction" | "duzeltme" | "fix" => "correction",
        "preference" | "tercih" | "pref" => "preference",
        "goal" | "hedef" | "amac" => "goal",
        "project" | "proje" => "project",
        "wip" | "todo" | "unfinished" | "yarim" | "open" | "acik" => "wip",
        "fact" | "bilgi" | "tech" | "technical" | "teknik" | "config" | "ayar" => "fact",
        "checkpoint" | "summary" | "ozet" | "session" | "oturum" => "checkpoint",
        "temp" | "temporary" | "gecici" => "temp",
        _ => return None,
    };
    Some(k)
}

// ---------------------------------------------------------------- text helpers

/// Lower-cased, Turkish-folded text with punctuation turned into spaces.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            'â' | 'à' | 'á' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'í' | 'ï' => 'i',
            'û' | 'ú' => 'u',
            'ô' | 'ó' => 'o',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Word stems for matching: folded words cut to five letters, so Turkish
/// suffixes still match (`sunucusu` / `sunucuda`, `notlar` / `notları`).
pub fn stems(s: &str) -> HashSet<String> {
    fold(s)
        .split(' ')
        .filter(|w| !w.is_empty() && !STOP.contains(w))
        .map(|w| w.chars().take(5).collect::<String>())
        .filter(|w| w.chars().count() >= 2 || w.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// Very common words that carry no topic (Turkish + English).
const STOP: &[&str] = &[
    "ve", "ile", "bir", "bu", "su", "o", "da", "de", "mi", "mu", "ne", "icin", "gibi", "daha",
    "cok", "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "is", "are", "be", "with",
    "my", "me", "i", "we", "what", "how", "ben", "benim", "sen",
];

/// Fingerprint of a fact's meaning-bearing text (tags, case, accents and
/// punctuation ignored): equal fingerprints are the same fact.
pub fn fingerprint(text: &str) -> String {
    let no_tags: String = text
        .split_whitespace()
        .filter(|w| !w.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let f = fold(&no_tags);
    hex::encode(&Sha256::digest(f.as_bytes())[..8])
}

/// Similarity of two facts (0..1): overlap coefficient blended with Jaccard,
/// the same measure `memory_review` uses.
pub fn similarity(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f32;
    inter / (a.len().min(b.len()) as f32) * 0.6 + inter / (a.union(b).count() as f32) * 0.4
}

/// Rough token count without a tokenizer: ~3.5 ASCII characters per token and
/// ~1.5 per other character (Turkish letters, emoji). Errs on the high side so
/// budgets hold for real tokenizers too.
pub fn est_tokens(s: &str) -> usize {
    let (mut ascii, mut other) = (0usize, 0usize);
    for c in s.chars() {
        if c.is_ascii() {
            ascii += 1;
        } else {
            other += 1;
        }
    }
    (ascii * 6 + other * 14).div_ceil(21)
}

/// Cuts `s` to about `tokens`, at a sentence or word boundary, with "…".
pub fn clip_tokens(s: &str, tokens: usize) -> String {
    if est_tokens(s) <= tokens {
        return s.to_string();
    }
    let mut end = 0;
    let mut last_word = 0;
    let mut last_sentence = 0;
    for (i, c) in s.char_indices() {
        if est_tokens(&s[..i]) + 1 > tokens {
            break;
        }
        end = i + c.len_utf8();
        if c == ' ' {
            last_word = i;
            if i > 0 && matches!(s[..i].chars().last(), Some('.' | '!' | '?' | ';')) {
                last_sentence = i;
            }
        }
    }
    let cut = if last_sentence > end / 2 {
        last_sentence
    } else if last_word > 0 {
        last_word
    } else {
        end
    };
    format!("{}…", s[..cut].trim_end())
}

static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(",
        r"-----BEGIN [A-Z ]*PRIVATE KEY",
        r"|\bsk-[A-Za-z0-9_-]{20,}",
        r"|\bgh[pousr]_[A-Za-z0-9]{30,}",
        r"|\bgithub_pat_[A-Za-z0-9_]{30,}",
        r"|\bxox[abprs]-[A-Za-z0-9-]{10,}",
        r"|\bAKIA[0-9A-Z]{16}\b",
        r"|\bAIza[0-9A-Za-z_-]{35}",
        r"|\beyJ[A-Za-z0-9_-]{15,}\.[A-Za-z0-9_-]{15,}\.",
        r"|\b(password|passwd|pwd|parola|şifre|sifre|api[_ -]?key|secret|token)\s*[:=]\s*\S{4,}",
        r")"
    ))
    .unwrap()
});

static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d[\d -]{11,22}\d").unwrap());

/// True when `s` looks like it holds a credential or a payment card number.
pub fn looks_secret(s: &str) -> bool {
    if SECRET.is_match(s) {
        return true;
    }
    DIGITS.find_iter(s).any(|m| {
        let d: Vec<u32> = m.as_str().chars().filter_map(|c| c.to_digit(10)).collect();
        (13..=19).contains(&d.len()) && luhn(&d)
    })
}

fn luhn(d: &[u32]) -> bool {
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| {
            if i % 2 == 1 {
                let y = x * 2;
                if y > 9 { y - 9 } else { y }
            } else {
                x
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// `key=` value: folded, spaces → `_`, only `[a-z0-9_.-]`.
pub fn clean_key(s: &str) -> Option<String> {
    let k: String = fold(s)
        .replace(' ', "_")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .take(60)
        .collect();
    (!k.is_empty()).then_some(k)
}

/// `project=` value: trimmed, spaces → `-`, no stamp syntax characters.
pub fn clean_project(s: &str) -> Option<String> {
    let p: String = s
        .trim()
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(60)
        .collect();
    (!p.is_empty()).then_some(p)
}

fn valid_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

// ---------------------------------------------------------------- records

/// One memory line of a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// 1-based line number.
    pub line: usize,
    /// The full line as written.
    pub raw: String,
    /// Indent and bullet (`- `).
    pub prefix: String,
    /// Fact text (with any `#tags`), without stamp and id.
    pub text: String,
    pub date: Option<String>,
    pub who: Option<String>,
    /// Stamp fields after date/writer, as written (`decision`, `key=os`, …).
    pub fields: Vec<String>,
    /// Had a stamp at all (older hand-written bullets don't).
    pub stamped: bool,
    pub id: String,
    pub explicit_id: bool,
    pub kind: &'static str,
    pub key: Option<String>,
    pub project: Option<String>,
    pub supersedes: Option<String>,
    pub superseded_by: Option<String>,
    pub until: Option<String>,
    /// Last day the fact was confirmed (remembered again or kept in review).
    pub confirmed: Option<String>,
    /// active | superseded | archived
    pub status: &'static str,
}

static BLOCK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s\^([A-Za-z0-9][A-Za-z0-9-]{0,40})\s*$").unwrap());
static STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+—\s+_([^—]*)_\s*$").unwrap());
static STAMP_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})(?:,\s*(.*))?$").unwrap());
static HISTORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^#{1,6}\s+(history|geçmiş|gecmis|archive|arşiv|arsiv)\s*$").unwrap()
});

fn is_field(f: &str) -> bool {
    parse_kind(f).is_some()
        || f.starts_with("key=")
        || f.starts_with("project=")
        || f.starts_with("until=")
        || f.starts_with("replaces ")
        || f.starts_with("superseded")
        || f.starts_with("confirmed=")
        || f == "archived"
        || f.starts_with("archived:")
}

/// Parses one bullet body (after the bullet) into text, stamp and id.
fn split_line(body: &str) -> (String, Option<String>, Option<String>) {
    let (rest, id) = match BLOCK_ID.captures(body) {
        Some(c) => (
            body[..c.get(0).unwrap().start()].to_string(),
            Some(c[1].to_string()),
        ),
        None => (body.to_string(), None),
    };
    if let Some(c) = STAMP.captures(&rest) {
        let inner = c[1].trim().to_string();
        let first = inner.split(" · ").next().unwrap_or("").trim();
        if STAMP_DATE.is_match(first) || is_field(first) {
            let text = rest[..c.get(0).unwrap().start()].trim_end().to_string();
            return (text, Some(inner), id);
        }
    }
    (rest.trim_end().to_string(), None, id)
}

fn legacy_id(path: &str, text: &str) -> String {
    let h = Sha256::digest(format!("{path}\n{}", fold(text)).as_bytes());
    format!("l{}", &hex::encode(h)[..6])
}

/// Memory records of a note, in file order.
pub fn parse(path: &str, content: &str) -> Vec<Record> {
    let skip = match crab_core::note::split_frontmatter(content) {
        (Some(_), body) => content[..content.len() - body.len()].lines().count(),
        (None, _) => 0,
    };
    let mut out: Vec<Record> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut fence = false;
    let mut history = false;
    for (i, l) in content.lines().enumerate().skip(skip) {
        let t = l.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if t.starts_with('#') && t.chars().nth(1).is_some_and(|c| c == '#' || c == ' ') {
            history = HISTORY.is_match(t.trim_end());
            continue;
        }
        let Some(body) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) else {
            continue;
        };
        if body.starts_with("[ ]") || body.starts_with("[x]") || body.starts_with("[X]") {
            continue;
        }
        let body = body.trim_end_matches('\r');
        let (text, stamp, id) = split_line(body);
        if text.trim().is_empty() {
            continue;
        }
        let prefix = l[..l.len() - t.len()].to_string() + &t[..2];
        let mut r = Record {
            line: i + 1,
            raw: l.trim_end_matches('\r').to_string(),
            prefix,
            text: text.trim().to_string(),
            date: None,
            who: None,
            fields: Vec::new(),
            stamped: stamp.is_some(),
            id: String::new(),
            explicit_id: id.is_some(),
            kind: "fact",
            key: None,
            project: None,
            supersedes: None,
            superseded_by: None,
            until: None,
            confirmed: None,
            status: "active",
        };
        if let Some(inner) = stamp {
            let mut parts = inner.split(" · ").map(str::trim);
            let first = parts.next().unwrap_or("");
            let mut rest: Vec<&str> = parts.collect();
            match STAMP_DATE.captures(first) {
                Some(c) => {
                    r.date = Some(c[1].to_string());
                    r.who = c.get(2).map(|w| w.as_str().trim().to_string());
                }
                None => rest.insert(0, first),
            }
            for f in rest.into_iter().filter(|f| !f.is_empty()) {
                if let Some(k) = parse_kind(f) {
                    r.kind = k;
                } else if let Some(v) = f.strip_prefix("key=") {
                    r.key = clean_key(v);
                } else if let Some(v) = f.strip_prefix("project=") {
                    r.project = clean_project(v);
                } else if let Some(v) = f.strip_prefix("until=") {
                    r.until = valid_date(v.trim()).then(|| v.trim().to_string());
                } else if let Some(v) = f.strip_prefix("confirmed=") {
                    r.confirmed = valid_date(v.trim()).then(|| v.trim().to_string());
                } else if let Some(v) = f.strip_prefix("replaces ") {
                    r.supersedes = Some(v.trim().trim_start_matches('^').to_string());
                } else if let Some(v) = f.strip_prefix("superseded by ") {
                    r.superseded_by = Some(v.trim().trim_start_matches('^').to_string());
                }
                r.fields.push(f.to_string());
            }
        }
        if history {
            r.status = if r.superseded_by.is_some() || r.fields.iter().any(|f| f == "superseded") {
                "superseded"
            } else {
                "archived"
            };
        }
        let mut id = id.unwrap_or_else(|| legacy_id(path, &r.text));
        if !seen.insert(id.clone()) {
            // The same id twice in one note (a copied line): keep both, distinctly.
            let mut n = 2;
            while !seen.insert(format!("{id}-{n}")) {
                n += 1;
            }
            id = format!("{id}-{n}");
        }
        r.id = id;
        out.push(r);
    }
    out
}

/// Writes a record back as one line.
pub fn render(r: &Record) -> String {
    let mut s = format!("{}{}", r.prefix, r.text);
    let mut stamp = Vec::new();
    if let Some(d) = &r.date {
        stamp.push(match &r.who {
            Some(w) if !w.is_empty() => format!("{d}, {w}"),
            _ => d.clone(),
        });
    }
    stamp.extend(r.fields.iter().cloned());
    if !stamp.is_empty() {
        let _ = write!(s, " — _{}_", stamp.join(" · "));
    }
    let _ = write!(s, " ^{}", r.id);
    s
}

/// A new record line.
#[allow(clippy::too_many_arguments)]
pub fn new_line(
    id: &str,
    text: &str,
    tags: &[String],
    who: &str,
    kind: &str,
    key: Option<&str>,
    project: Option<&str>,
    until: Option<&str>,
    replaces: Option<&str>,
) -> String {
    let tag_str: String = tags
        .iter()
        .map(|t| t.trim().trim_start_matches('#'))
        .filter(|t| !t.is_empty())
        .map(|t| format!(" #{}", t.replace(' ', "-")))
        .collect();
    let mut fields = vec![format!(
        "{}, {}",
        chrono::Local::now().format("%Y-%m-%d"),
        who
    )];
    if kind != "fact" {
        fields.push(kind.to_string());
    }
    if let Some(k) = key {
        fields.push(format!("key={k}"));
    }
    if let Some(p) = project {
        fields.push(format!("project={p}"));
    }
    if let Some(u) = until {
        fields.push(format!("until={u}"));
    }
    if let Some(o) = replaces {
        fields.push(format!("replaces ^{o}"));
    }
    format!(
        "- {}{tag_str} — _{}_ ^{id}",
        text.replace(['\n', '\r'], " ").trim(),
        fields.join(" · ")
    )
}

/// Inserts an active record line: after the last line before a history heading,
/// or at the end of the note.
pub fn insert_active(content: &str, line: &str) -> String {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut fence = false;
    let mut hist = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && HISTORY.is_match(t) {
            hist = Some(i);
            break;
        }
    }
    match hist {
        None => {
            let mut s = content.trim_end_matches(['\n', '\r']).to_string();
            if s.is_empty() {
                return format!("{line}\n");
            }
            // Directly under a bullet list keep it in the list; otherwise leave a blank line.
            let last = s.lines().last().unwrap_or("").trim_start();
            let in_list = last.starts_with("- ") || last.starts_with("* ") || last.is_empty();
            s.push('\n');
            if !in_list {
                s.push('\n');
            }
            s.push_str(line);
            s.push('\n');
            s
        }
        Some(h) => {
            let mut k = h;
            while k > 0 && lines[k - 1].trim().is_empty() {
                k -= 1;
            }
            let mut out: Vec<String> = lines[..k].iter().map(|s| s.to_string()).collect();
            out.push(line.to_string());
            out.push(String::new());
            out.extend(lines[h..].iter().map(|s| s.to_string()));
            out.join("\n")
        }
    }
}

/// Appends a line under the history heading (created at the end if missing).
pub fn insert_history(content: &str, line: &str) -> String {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut fence = false;
    let mut hist = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && HISTORY.is_match(t) {
            hist = Some(i);
            break;
        }
    }
    match hist {
        None => format!(
            "{}\n\n{HISTORY_HEADING}\n\n{line}\n",
            content.trim_end_matches(['\n', '\r'])
        ),
        Some(h) => {
            // End of the history section: the next heading or the end of the note.
            let mut end = lines.len();
            for (i, l) in lines.iter().enumerate().skip(h + 1) {
                if l.trim_start().starts_with('#') && l.trim_start()[1..].starts_with([' ', '#']) {
                    end = i;
                    break;
                }
            }
            let mut k = end;
            while k > h + 1 && lines[k - 1].trim().is_empty() {
                k -= 1;
            }
            let mut out: Vec<String> = lines[..k].iter().map(|s| s.to_string()).collect();
            if k == h + 1 {
                out.push(String::new());
            }
            out.push(line.to_string());
            if end < lines.len() {
                out.push(String::new());
            }
            out.extend(lines[end..].iter().map(|s| s.to_string()));
            let mut s = out.join("\n");
            if end == lines.len() && !s.ends_with('\n') {
                s.push('\n');
            }
            s
        }
    }
}

// ---------------------------------------------------------------- index rows

/// A record as stored in the index.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: String,
    pub path: String,
    pub raw: String,
    pub text: String,
    pub kind: String,
    pub key: Option<String>,
    pub project: Option<String>,
    pub status: String,
    pub date: Option<String>,
    pub who: Option<String>,
    pub until: Option<String>,
    pub confirmed: Option<String>,
    pub seq: i64,
}

/// A removed record (for `since` reads).
#[derive(Debug, Clone)]
pub struct Gone {
    pub id: String,
    pub path: String,
    pub project: Option<String>,
    pub private: bool,
    pub seq: i64,
}

fn sig(r: &Record) -> String {
    hex::encode(&Sha256::digest(format!("{}\n{}", r.raw, r.status).as_bytes())[..8])
}

fn meta_get(conn: &rusqlite::Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
        .optional()
}

fn meta_set(conn: &rusqlite::Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        params![key, value],
    )?;
    Ok(())
}

fn next_seq(conn: &rusqlite::Connection) -> rusqlite::Result<i64> {
    let cur: i64 = meta_get(conn, "memory_seq")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    meta_set(conn, "memory_seq", &(cur + 1).to_string())?;
    Ok(cur + 1)
}

fn row_from(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        path: r.get(1)?,
        raw: r.get(2)?,
        text: r.get(3)?,
        kind: r.get(4)?,
        key: r.get(5)?,
        project: r.get(6)?,
        status: r.get(7)?,
        date: r.get(8)?,
        who: r.get(9)?,
        until: r.get(10)?,
        seq: r.get(11)?,
        confirmed: r.get(12)?,
    })
}

const ROW_COLS: &str = "id,path,raw,text,kind,key,project,status,date,who,until,seq,confirmed";

/// Brings the `memory` rows of one note in line with its text. `content` is
/// None when the note is gone (or outside the memory folder). Records whose line
/// did not change keep their `seq`; changed ones get a new one; removed ones
/// leave a tombstone.
pub(crate) fn sync_note(
    tx: &rusqlite::Connection,
    path: &str,
    content: Option<&str>,
    prefix: &str,
    private: bool,
) -> rusqlite::Result<()> {
    let recs = match content {
        Some(c) if in_memory_dir(path, prefix) => parse(path, c),
        _ => Vec::new(),
    };
    let existing: HashMap<String, (String, i64)> = {
        let mut st = tx.prepare_cached("SELECT id, sig, line FROM memory WHERE path=?1")?;
        st.query_map([path], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect::<rusqlite::Result<_>>()?
    };
    if recs.is_empty() && existing.is_empty() {
        return Ok(());
    }
    let mut keep: HashSet<&str> = HashSet::new();
    for r in &recs {
        keep.insert(r.id.as_str());
        let s = sig(r);
        match existing.get(&r.id) {
            Some((old, line)) if *old == s => {
                if *line != r.line as i64 {
                    tx.execute(
                        "UPDATE memory SET line=?3 WHERE path=?1 AND id=?2",
                        params![path, r.id, r.line as i64],
                    )?;
                }
            }
            _ => {
                let seq = next_seq(tx)?;
                tx.execute(
                    "INSERT INTO memory(id,path,line,raw,text,fp,kind,key,project,status,date,who,until,seq,sig,confirmed)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
                     ON CONFLICT(path,id) DO UPDATE SET line=?3,raw=?4,text=?5,fp=?6,kind=?7,key=?8,
                       project=?9,status=?10,date=?11,who=?12,until=?13,seq=?14,sig=?15,confirmed=?16",
                    params![
                        r.id,
                        path,
                        r.line as i64,
                        r.raw,
                        r.text,
                        fingerprint(&r.text),
                        r.kind,
                        r.key,
                        r.project,
                        r.status,
                        r.date,
                        r.who,
                        r.until,
                        seq,
                        s,
                        r.confirmed
                    ],
                )?;
            }
        }
    }
    for id in existing.keys().filter(|id| !keep.contains(id.as_str())) {
        let project: Option<String> = tx
            .query_row(
                "SELECT project FROM memory WHERE path=?1 AND id=?2",
                params![path, id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        tx.execute(
            "DELETE FROM memory WHERE path=?1 AND id=?2",
            params![path, id],
        )?;
        let seq = next_seq(tx)?;
        tx.execute(
            "INSERT INTO memory_gone(id,path,project,private,seq) VALUES(?1,?2,?3,?4,?5)",
            params![id, path, project, private, seq],
        )?;
    }
    prune_gone(tx)
}

fn prune_gone(tx: &rusqlite::Connection) -> rusqlite::Result<()> {
    let n: i64 = tx.query_row("SELECT COUNT(*) FROM memory_gone", [], |r| r.get(0))?;
    if n > MAX_GONE {
        let cut: i64 = tx.query_row(
            "SELECT seq FROM memory_gone ORDER BY seq DESC LIMIT 1 OFFSET ?1",
            [MAX_GONE],
            |r| r.get(0),
        )?;
        tx.execute("DELETE FROM memory_gone WHERE seq<=?1", [cut])?;
        meta_set(tx, "memory_gone_floor", &cut.to_string())?;
    }
    Ok(())
}

pub fn in_memory_dir(path: &str, prefix: &str) -> bool {
    path.starts_with(prefix) && path.ends_with(".md")
}

pub fn migrate_memory_tables(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    let has_confirmed = match conn.prepare("PRAGMA table_info(memory)") {
        Ok(mut st) => {
            let cols: Vec<String> = st
                .query_map([], |r| r.get(1))
                .map(|it| it.filter_map(Result::ok).collect())
                .unwrap_or_default();
            cols.is_empty() || cols.iter().any(|c| c == "confirmed")
        }
        Err(_) => true,
    };
    if !has_confirmed {
        conn.execute_batch(
            "DROP TABLE IF EXISTS memory; DROP TABLE IF EXISTS memory_gone;
             DELETE FROM meta WHERE key='memory_ver';",
        )?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS memory(
            id TEXT NOT NULL,
            path TEXT NOT NULL,
            line INTEGER NOT NULL,
            raw TEXT NOT NULL,
            text TEXT NOT NULL,
            fp TEXT NOT NULL,
            kind TEXT NOT NULL,
            key TEXT,
            project TEXT,
            status TEXT NOT NULL,
            date TEXT,
            who TEXT,
            until TEXT,
            seq INTEGER NOT NULL,
            sig TEXT NOT NULL,
            confirmed TEXT,
            PRIMARY KEY(path, id)
        );
        CREATE INDEX IF NOT EXISTS memory_fp ON memory(fp);
        CREATE INDEX IF NOT EXISTS memory_id ON memory(id);
        CREATE TABLE IF NOT EXISTS memory_gone(
            id TEXT NOT NULL,
            path TEXT NOT NULL,
            project TEXT,
            private INTEGER NOT NULL,
            seq INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS memory_gone_seq ON memory_gone(seq);
        CREATE TABLE IF NOT EXISTS memory_usage(
            id TEXT PRIMARY KEY,
            served INTEGER NOT NULL,
            last_served INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

pub trait MemoryStoreExt {
    #[allow(dead_code)]
    fn memory_migrate(&self) -> anyhow::Result<()>;
    fn set_memory_dir(&mut self, dir: &str) -> anyhow::Result<()>;
    fn memory_prefix(&self) -> String;
    fn memory_rows(&self) -> anyhow::Result<Vec<Row>>;
    fn memory_rows_in(&self, path: &str) -> anyhow::Result<Vec<Row>>;
    fn memory_by_fp(&self, fp: &str) -> anyhow::Result<Vec<Row>>;
    fn memory_by_id(&self, id: &str) -> anyhow::Result<Vec<Row>>;
    fn memory_gone_since(&self, seq: i64) -> anyhow::Result<Vec<Gone>>;
    fn memory_state(&self) -> anyhow::Result<(String, i64, i64)>;
    fn memory_served(&self, ids: &[&str]) -> anyhow::Result<()>;
    fn memory_usage(&self) -> anyhow::Result<HashMap<String, i64>>;
    fn memory_aliases(&self) -> anyhow::Result<HashMap<String, Vec<String>>>;
    fn memory_id_used(&self, id: &str) -> anyhow::Result<bool>;
}

impl MemoryStoreExt for Index {
    /// Creates the memory tables (idempotent). Called from [`Index::open`].
    fn memory_migrate(&self) -> anyhow::Result<()> {
        // The rows are derived data: an older shape is dropped and rebuilt
        // from the notes by `set_memory_dir` (its version check fails).
        let has_confirmed = {
            let mut st = self.conn.prepare("PRAGMA table_info(memory)")?;
            let cols = st
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<Result<Vec<_>, _>>()?;
            cols.is_empty() || cols.iter().any(|c| c == "confirmed")
        };
        if !has_confirmed {
            self.conn.execute_batch(
                "DROP TABLE IF EXISTS memory; DROP TABLE IF EXISTS memory_gone;
                 DELETE FROM meta WHERE key='memory_ver';",
            )?;
        }
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS memory(
                id TEXT NOT NULL,
                path TEXT NOT NULL,
                line INTEGER NOT NULL,
                raw TEXT NOT NULL,
                text TEXT NOT NULL,
                fp TEXT NOT NULL,
                kind TEXT NOT NULL,
                key TEXT,
                project TEXT,
                status TEXT NOT NULL,
                date TEXT,
                who TEXT,
                until TEXT,
                seq INTEGER NOT NULL,
                sig TEXT NOT NULL,
                confirmed TEXT,
                PRIMARY KEY(path, id)
            );
            CREATE INDEX IF NOT EXISTS memory_fp ON memory(fp);
            CREATE INDEX IF NOT EXISTS memory_id ON memory(id);
            CREATE TABLE IF NOT EXISTS memory_gone(
                id TEXT NOT NULL,
                path TEXT NOT NULL,
                project TEXT,
                private INTEGER NOT NULL,
                seq INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS memory_gone_seq ON memory_gone(seq);
            -- How often a fact was shown (not derived from the notes: survives rebuilds).
            CREATE TABLE IF NOT EXISTS memory_usage(
                id TEXT PRIMARY KEY,
                served INTEGER NOT NULL,
                last_served INTEGER NOT NULL
            );",
        )?;
        Ok(())
    }

    /// Sets the memory folder. The derived rows are rebuilt from the indexed notes
    /// when the folder or the row format changed (also on the first start of an
    /// existing vault after an upgrade). A rebuild starts a new epoch, which turns
    /// every earlier `since` cursor into a full read.
    fn set_memory_dir(&mut self, dir: &str) -> anyhow::Result<()> {
        let prefix = format!("{}/", dir.trim_matches('/'));
        // Compared before it is overwritten, or a changed folder would never be noticed.
        let same_dir = meta_get(&self.conn, "memory_dir")?.as_deref() == Some(prefix.as_str());
        meta_set(&self.conn, "memory_dir", &prefix)?;
        let same_ver = meta_get(&self.conn, "memory_ver")?.and_then(|v| v.parse::<i64>().ok())
            == Some(MEMORY_VERSION);
        if same_dir && same_ver && meta_get(&self.conn, "memory_epoch")?.is_some() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM memory", [])?;
        tx.execute("DELETE FROM memory_gone", [])?;
        meta_set(&tx, "memory_seq", "0")?;
        meta_set(&tx, "memory_gone_floor", "0")?;
        let rows: Vec<(String, String, bool)> = {
            let mut st = tx.prepare(
                "SELECT path, content, private FROM notes WHERE substr(path,1,length(?1))=?1",
            )?;
            st.query_map([&prefix], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (path, content, private) in &rows {
            sync_note(&tx, path, Some(content), &prefix, *private)?;
        }
        let mut b = [0u8; 4];
        let _ = getrandom::fill(&mut b);
        meta_set(&tx, "memory_epoch", &hex::encode(b))?;
        meta_set(&tx, "memory_dir", &prefix)?;
        meta_set(&tx, "memory_ver", &MEMORY_VERSION.to_string())?;
        tx.commit()?;
        Ok(())
    }

    fn memory_prefix(&self) -> String {
        meta_get(&self.conn, "memory_dir")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Memory/".into())
    }

    fn memory_rows(&self) -> anyhow::Result<Vec<Row>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {ROW_COLS} FROM memory"))?;
        Ok(st.query_map([], row_from)?.collect::<Result<_, _>>()?)
    }

    fn memory_rows_in(&self, path: &str) -> anyhow::Result<Vec<Row>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {ROW_COLS} FROM memory WHERE path=?1 ORDER BY line"
        ))?;
        Ok(st.query_map([path], row_from)?.collect::<Result<_, _>>()?)
    }

    fn memory_by_fp(&self, fp: &str) -> anyhow::Result<Vec<Row>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {ROW_COLS} FROM memory WHERE fp=?1"))?;
        Ok(st.query_map([fp], row_from)?.collect::<Result<_, _>>()?)
    }

    fn memory_by_id(&self, id: &str) -> anyhow::Result<Vec<Row>> {
        let mut st = self
            .conn
            .prepare_cached(&format!("SELECT {ROW_COLS} FROM memory WHERE id=?1"))?;
        Ok(st.query_map([id], row_from)?.collect::<Result<_, _>>()?)
    }

    fn memory_gone_since(&self, seq: i64) -> anyhow::Result<Vec<Gone>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id,path,project,private,seq FROM memory_gone WHERE seq>?1 ORDER BY seq",
        )?;
        Ok(st
            .query_map([seq], |r| {
                Ok(Gone {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    project: r.get(2)?,
                    private: r.get(3)?,
                    seq: r.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()?)
    }

    /// (epoch, newest seq, oldest seq a `since` read can still answer).
    fn memory_state(&self) -> anyhow::Result<(String, i64, i64)> {
        let num = |k: &str| -> anyhow::Result<i64> {
            Ok(meta_get(&self.conn, k)?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0))
        };
        Ok((
            meta_get(&self.conn, "memory_epoch")?.unwrap_or_default(),
            num("memory_seq")?,
            num("memory_gone_floor")?,
        ))
    }

    /// Counts one showing of each id.
    fn memory_served(&self, ids: &[&str]) -> anyhow::Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let now = crab_core::index::now_ms();
        let mut st = self.conn.prepare_cached(
            "INSERT INTO memory_usage(id,served,last_served) VALUES(?1,1,?2)
             ON CONFLICT(id) DO UPDATE SET served=served+1, last_served=?2",
        )?;
        for id in ids {
            st.execute(params![id, now])?;
        }
        Ok(())
    }

    /// id → times shown.
    fn memory_usage(&self) -> anyhow::Result<HashMap<String, i64>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT id, served FROM memory_usage")?;
        Ok(st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }

    /// `aliases` of memory notes (person notes): path → names.
    fn memory_aliases(&self) -> anyhow::Result<HashMap<String, Vec<String>>> {
        let mut st = self.conn.prepare_cached(
            "SELECT path, frontmatter FROM notes
             WHERE substr(path,1,length(?1))=?1 AND frontmatter LIKE '%aliases%'",
        )?;
        let rows: Vec<(String, String)> = st
            .query_map([&self.memory_prefix()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(p, fm)| {
                let v: Value = serde_json::from_str(&fm).ok()?;
                let a: Vec<String> = match v.get("aliases")? {
                    Value::Array(a) => a
                        .iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect(),
                    Value::String(s) => vec![s.clone()],
                    _ => return None,
                };
                (!a.is_empty()).then_some((p, a))
            })
            .collect())
    }

    /// True when a record id is in use anywhere (new ids must be unique).
    fn memory_id_used(&self, id: &str) -> anyhow::Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM memory WHERE id=?1 LIMIT 1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

// ---------------------------------------------------------------- remember

/// Most a checkpoint may take (estimated tokens): it is read at the start of
/// the next session, so it stays a few lines.
pub const MAX_CHECKPOINT_TOKENS: usize = 160;

/// Where a session stopped: what got done, what comes next, what is open.
#[derive(Debug, Default, Clone)]
pub struct Checkpoint {
    pub done: Option<String>,
    pub next: Option<String>,
    pub open: Vec<String>,
    /// Notes the work is in (`[[links]]` in the record).
    pub refs: Vec<String>,
}

impl Checkpoint {
    pub fn from_json(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let s = |k: &str| {
            o.get(k)
                .and_then(Value::as_str)
                .map(|x| x.replace(['\n', '\r'], " ").trim().to_string())
                .filter(|x| !x.is_empty())
        };
        let list = |k: &str| -> Vec<String> {
            match o.get(k) {
                Some(Value::Array(a)) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|x| x.replace(['\n', '\r'], " ").trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect(),
                Some(Value::String(x)) if !x.trim().is_empty() => vec![x.trim().to_string()],
                _ => Vec::new(),
            }
        };
        Some(Self {
            done: s("done"),
            next: s("next"),
            open: list("open"),
            refs: list("refs"),
        })
    }

    /// One line: `done: …; next: …; open: a, b; see [[x]]`. `fallback` (the
    /// fact) stands in for a missing `done`.
    fn text(&self, fallback: &str) -> String {
        let mut parts = Vec::new();
        let done = self
            .done
            .clone()
            .or_else(|| Some(fallback.trim().to_string()).filter(|f| !f.is_empty()));
        if let Some(d) = done {
            parts.push(format!("done: {d}"));
        }
        if let Some(n) = &self.next {
            parts.push(format!("next: {n}"));
        }
        if !self.open.is_empty() {
            parts.push(format!("open: {}", self.open.join(", ")));
        }
        if !self.refs.is_empty() {
            let links: Vec<String> = self
                .refs
                .iter()
                .map(|r| format!("[[{}]]", r.trim_end_matches(".md").replace(['[', ']'], "")))
                .collect();
            parts.push(format!("see {}", links.join(", ")));
        }
        parts.join("; ")
    }
}

/// What `remember` was asked to do.
#[derive(Debug, Default, Clone)]
pub struct MemInput {
    pub fact: String,
    pub topic: Option<String>,
    pub tags: Vec<String>,
    pub kind: Option<String>,
    pub key: Option<String>,
    pub project: Option<String>,
    pub supersedes: Option<String>,
    pub until: Option<String>,
    pub checkpoint: Option<Checkpoint>,
    /// Id of a fact to move under History (the fact is the reason).
    pub archive: Option<String>,
    /// A person in the user's life: the fact goes to `Memory/People/<name>.md`.
    pub person: Option<String>,
    pub source: String,
}

#[derive(Debug, PartialEq)]
pub enum MemOutcome {
    Saved {
        id: String,
        path: String,
        replaced: Option<String>,
    },
    /// Already remembered: nothing new written (at most its confirmed date).
    Duplicate { id: String },
    /// Waiting in the approval queue.
    Queued {
        pending_id: i64,
        similar: Option<String>,
        reason: &'static str,
    },
    /// Moved under History.
    Archived { id: String, path: String },
}

impl MemOutcome {
    /// The short JSON an MCP client gets back.
    pub fn to_json(&self) -> String {
        match self {
            MemOutcome::Saved {
                id, replaced: None, ..
            } => json!({"ok": true, "id": id}),
            MemOutcome::Saved {
                id,
                replaced: Some(r),
                ..
            } => json!({"ok": true, "id": id, "replaced": r}),
            MemOutcome::Duplicate { id } => json!({"ok": true, "id": id, "dup": true}),
            MemOutcome::Queued { similar, .. } => match similar {
                Some(s) => json!({"ok": true, "queued": true, "similar": s}),
                None => json!({"ok": true, "queued": true}),
            },
            MemOutcome::Archived { id, .. } => json!({"ok": true, "archived": id}),
        }
        .to_string()
    }
}

/// Kinds whose near-identical wording on the same topic may contradict an
/// existing record: without an explicit `key`/`supersedes`, those go to review.
fn conflict_prone(kind: &str) -> bool {
    matches!(kind, "rule" | "decision" | "correction" | "preference")
}

/// Same topic, same kind, these shared words (Jaccard) and the same numbers:
/// the same fact in slightly other words.
const NEAR_DUPLICATE: f32 = 0.85;

fn near_duplicate(x: &str, y: &str) -> bool {
    // Numbers must match in the same order ("4 GB" is not "8 GB", "1 2" not "2 1").
    let nums = |s: &str| -> Vec<String> {
        fold(s)
            .split(' ')
            .filter(|w| w.chars().any(|c| c.is_ascii_digit()))
            .map(String::from)
            .collect()
    };
    let (a, b) = (stems(x), stems(y));
    if a.is_empty() || b.is_empty() || nums(x) != nums(y) {
        return false;
    }
    let inter = a.intersection(&b).count() as f32;
    inter / a.union(&b).count() as f32 >= NEAR_DUPLICATE
}

/// Parsed, validated input ready to write.
struct Clean {
    text: String,
    kind: &'static str,
    key: Option<String>,
    project: Option<String>,
    until: Option<String>,
    supersedes: Option<String>,
    inference: bool,
}

fn clean_input(i: &MemInput) -> AResult<Clean> {
    let (text, checkpoint) = match &i.checkpoint {
        Some(cp) => (cp.text(&i.fact), true),
        None => (i.fact.replace(['\n', '\r'], " ").trim().to_string(), false),
    };
    if text.is_empty() {
        return Err(AppError::BadRequest(if checkpoint {
            "checkpoint needs done, next or open".into()
        } else {
            "fact must not be empty".into()
        }));
    }
    if checkpoint {
        if est_tokens(&text) > MAX_CHECKPOINT_TOKENS {
            return Err(AppError::BadRequest(format!(
                "checkpoint too long (~{} tokens, max {MAX_CHECKPOINT_TOKENS}) — keep done/next/open to a few words each",
                est_tokens(&text)
            )));
        }
    } else if text.chars().count() > MAX_FACT_CHARS {
        return Err(AppError::BadRequest(format!(
            "fact too long (max {MAX_FACT_CHARS} characters) — keep it to one or two sentences"
        )));
    }
    if looks_secret(&text) {
        return Err(AppError::BadRequest(
            "this looks like a password, key or card number — not saved".into(),
        ));
    }
    let raw_kind = i.kind.as_deref().map(str::trim).filter(|k| !k.is_empty());
    let inference = !checkpoint
        && raw_kind.is_some_and(|k| {
            matches!(
                fold(k).as_str(),
                "inference" | "guess" | "cikarim" | "tahmin"
            )
        });
    let kind = match raw_kind {
        _ if checkpoint => "checkpoint",
        None => "fact",
        Some(_) if inference => "fact",
        Some(k) => parse_kind(k).ok_or_else(|| {
            AppError::BadRequest(format!(
                "unknown kind '{k}' — use one of: {}",
                KINDS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")
            ))
        })?,
    };
    let until = match i.until.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) if valid_date(u) => Some(u.to_string()),
        Some(u) => {
            return Err(AppError::BadRequest(format!(
                "until must be YYYY-MM-DD, got '{u}'"
            )));
        }
        None => None,
    };
    Ok(Clean {
        text,
        kind,
        // One live checkpoint per project: the new one replaces the last.
        key: if checkpoint {
            Some("checkpoint".into())
        } else {
            i.key.as_deref().and_then(clean_key)
        },
        project: i.project.as_deref().and_then(clean_project),
        until,
        supersedes: i
            .supersedes
            .as_deref()
            .map(|s| s.trim().trim_start_matches('^').to_string())
            .filter(|s| !s.is_empty()),
        inference,
    })
}

fn same_project(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => fold(x) == fold(y),
        _ => false,
    }
}

/// A free-text stamp field value: no stamp syntax, one short line.
fn field_text(s: &str) -> String {
    let t: String = s
        .replace(['·', '_', '—', '^', '\n', '\r'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    t.chars().take(80).collect()
}

impl App {
    pub(crate) fn new_memory_id(&self) -> AResult<String> {
        for _ in 0..16 {
            let mut b = [0u8; 4];
            getrandom::fill(&mut b).map_err(|e| AppError::Other(anyhow::anyhow!("{e}")))?;
            let id = format!("m{}", &hex::encode(b)[..6]);
            if !self.idx().memory_id_used(&id)? {
                return Ok(id);
            }
        }
        Err(AppError::Other(anyhow::anyhow!(
            "could not pick a free memory id"
        )))
    }

    /// The topic a record goes to: its topic, else its project, else Inbox.
    fn record_topic(input: &MemInput) -> Option<String> {
        input
            .topic
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from)
            .or_else(|| input.project.as_deref().and_then(clean_project))
    }

    /// `Memory/<topic>.md`, reusing an existing topic note whose name matches
    /// ignoring case and accents (`mindcrab` → `Memory/MindCrab.md`).
    pub fn resolve_topic_path(&self, topic: Option<&str>) -> String {
        let path = self.memory_topic_path(topic);
        if topic.is_none() || self.vault.exists(&path) {
            return path;
        }
        let want = fold(topic_stem(&path));
        let prefix = self.idx().memory_prefix().trim_end_matches('/').to_string();
        let found = self
            .idx()
            .list(Some(&prefix), false, 10_000)
            .ok()
            .and_then(|notes| {
                notes
                    .into_iter()
                    .map(|m| m.path)
                    .filter(|p| p.matches('/').count() == path.matches('/').count())
                    .find(|p| fold(topic_stem(p)) == want)
            });
        found.unwrap_or(path)
    }

    /// The note `remember_record` writes to (for permission checks).
    pub fn memory_target_path(&self, input: &MemInput) -> String {
        match input
            .person
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            Some(p) => self.resolve_person_path(p),
            None => self.resolve_topic_path(Self::record_topic(input).as_deref()),
        }
    }

    /// `Memory/People/<name>.md`, reusing an existing person note whose name or
    /// one of whose `aliases` matches (ignoring case and accents).
    pub fn resolve_person_path(&self, name: &str) -> String {
        let clean: String = name
            .trim()
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        let dir = format!("{}/People", self.settings.memory_dir);
        let path = format!("{dir}/{}.md", clean.trim_start_matches('.'));
        if self.vault.exists(&path) {
            return path;
        }
        let want = fold(name);
        let aliases = self.idx().memory_aliases().unwrap_or_default();
        let found = self
            .idx()
            .list(Some(&dir), false, 10_000)
            .ok()
            .and_then(|notes| {
                notes.into_iter().map(|m| m.path).find(|p| {
                    fold(topic_stem(p)) == want
                        || aliases
                            .get(p)
                            .is_some_and(|a| a.iter().any(|x| fold(x) == want))
                })
            });
        found.unwrap_or(path)
    }

    /// Rewrites one record line of `path` (found by id and its indexed text).
    /// Call with the write lock held.
    fn rewrite_record(
        &self,
        row: &Row,
        source: &str,
        change: impl FnOnce(&str, Record) -> String,
    ) -> AResult<()> {
        let content = self.vault.read(&row.path)?;
        let rec = parse(&row.path, &content)
            .into_iter()
            .find(|r| r.id == row.id && r.raw == row.raw)
            .ok_or_else(|| AppError::Conflict("the memory changed meanwhile — try again".into()))?;
        let new = change(&content, rec);
        if new != content {
            self.persist(&row.path, &new, source)?;
        }
        Ok(())
    }

    /// Marks a record as still true today (`confirmed=` in its stamp). No write
    /// when it was written or confirmed today already. Call with the write lock.
    fn confirm_locked(&self, row: &Row, source: &str) -> AResult<()> {
        let t = today();
        if row.date.as_deref() == Some(t.as_str()) || row.confirmed.as_deref() == Some(t.as_str()) {
            return Ok(());
        }
        self.rewrite_record(row, source, |content, mut rec| {
            rec.fields.retain(|f| !f.starts_with("confirmed="));
            rec.fields.push(format!("confirmed={t}"));
            replace_line(content, rec.line, &render(&rec))
        })
    }

    /// Confirms a record from the web UI ("still true").
    pub fn confirm_record(&self, id: &str, source: &str) -> AResult<()> {
        let _w = self.wlock();
        let row = self
            .idx()
            .memory_by_id(id)?
            .into_iter()
            .find(|r| r.status == "active")
            .ok_or_else(|| AppError::NotFound(format!("no active memory ^{id}")))?;
        self.confirm_locked(&row, source)
    }

    /// Moves a record under History as archived (with an optional reason). The
    /// AI may do this directly in the manual and autonomous profiles; in the
    /// others it waits for the user's approval.
    pub fn archive_record(
        &self,
        id: &str,
        reason: Option<&str>,
        view: Option<&AiView>,
        profile: Profile,
        source: &str,
    ) -> AResult<MemOutcome> {
        let id = id.trim().trim_start_matches('^');
        let _w = self.wlock();
        let row = self
            .idx()
            .memory_by_id(id)?
            .into_iter()
            .find(|r| r.status == "active" && view.is_none_or(|v| v.can_read(&r.path)))
            .ok_or_else(|| AppError::BadRequest(format!("no active memory ^{id}")))?;
        if view.is_some_and(|v| !v.can_change(&row.path)) {
            return Err(AppError::BadRequest(format!(
                "this connection may not change '{}'",
                row.path
            )));
        }
        let reason = reason.map(field_text).filter(|r| !r.is_empty());
        if view.is_some() && !profile.archives() {
            for p in self.idx().pending()? {
                if p.meta["action"] == "archive" && p.meta["target"] == id {
                    return Ok(MemOutcome::Queued {
                        pending_id: p.id,
                        similar: Some(id.into()),
                        reason: "archive",
                    });
                }
            }
            let meta =
                json!({"action": "archive", "target": id, "reason": reason, "kind": row.kind});
            let pid = self.idx().add_pending_meta(
                source,
                Some(topic_stem(&row.path)),
                &row.text,
                &[],
                &meta,
            )?;
            return Ok(MemOutcome::Queued {
                pending_id: pid,
                similar: Some(id.into()),
                reason: "archive",
            });
        }
        self.rewrite_record(&row, source, |content, mut rec| {
            rec.fields.push(match &reason {
                Some(r) => format!("archived: {r}"),
                None => "archived".into(),
            });
            let mut lines: Vec<&str> = content.split('\n').collect();
            lines.remove(rec.line - 1);
            insert_history(&lines.join("\n"), &render(&rec))
        })?;
        Ok(MemOutcome::Archived {
            id: id.into(),
            path: row.path,
        })
    }

    /// Stores a memory record (or finds it already stored, or queues it for
    /// approval). `view` limits which existing records are considered (MCP);
    /// the caller has already checked that the topic note is writable. The
    /// profile decides what waits for approval. `checked` skips the "may
    /// contradict" queueing (the user approved this exact record).
    pub fn remember_record(
        &self,
        input: &MemInput,
        view: Option<&AiView>,
        profile: Profile,
        checked: bool,
    ) -> AResult<MemOutcome> {
        if let Some(id) = input.archive.as_deref().filter(|a| !a.trim().is_empty()) {
            let reason = Some(input.fact.as_str()).filter(|f| !f.trim().is_empty());
            return self.archive_record(id, reason, view, profile, &input.source);
        }
        let review = profile == Profile::Review;
        let c = clean_input(input)?;
        let topic = Self::record_topic(input);
        if input.checkpoint.is_some() && topic.is_none() {
            return Err(AppError::BadRequest(
                "a checkpoint needs a project (or topic)".into(),
            ));
        }
        let person = input
            .person
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        // The one place that writes: checked here too, whatever the caller did.
        let path = Vault::clean_note(&self.memory_target_path(input))
            .map_err(|e| AppError::BadRequest(e.to_string()))?;
        if view.is_some_and(|v| !v.can_change(&path)) {
            return Err(AppError::BadRequest(
                "this connection may not change that memory topic".into(),
            ));
        }
        let visible = |p: &str| view.is_none_or(|v| v.can_read(p));
        let fp = fingerprint(&c.text);
        let queue = |reason: &'static str, similar: Option<String>| -> AResult<MemOutcome> {
            let meta = json!({
                "kind": c.kind, "key": c.key, "project": c.project, "until": c.until,
                "supersedes": c.supersedes, "reason": reason, "similar": similar,
                "person": person,
            });
            // The same fact already waiting: don't queue it twice.
            for p in self.idx().pending()? {
                if p.meta.get("action").is_none() && fingerprint(&p.fact) == fp {
                    return Ok(MemOutcome::Queued {
                        pending_id: p.id,
                        similar,
                        reason,
                    });
                }
            }
            let id = self.idx().add_pending_meta(
                &input.source,
                topic.as_deref(),
                &c.text,
                &input.tags,
                &meta,
            )?;
            Ok(MemOutcome::Queued {
                pending_id: id,
                similar,
                reason,
            })
        };
        // One writer at a time: the duplicate check, the supersede and the write
        // see the same note text.
        let _w = self.wlock();
        let dup = self
            .idx()
            .memory_by_fp(&fp)?
            .into_iter()
            .find(|r| r.status == "active" && visible(&r.path));
        if let Some(d) = dup {
            // Saying it again confirms it is still true.
            if !review && view.is_none_or(|v| v.can_change(&d.path)) {
                self.confirm_locked(&d, &input.source)?;
            }
            return Ok(MemOutcome::Duplicate { id: d.id });
        }
        if c.inference {
            // A guess is never stored as something the user said.
            return queue("inference", None);
        }
        let rows: Vec<Row> = self
            .idx()
            .memory_rows_in(&path)?
            .into_iter()
            .filter(|r| r.status == "active")
            .collect();
        // The same fact in slightly other words, same topic and kind.
        let mine = stems(&c.text);
        let near = rows
            .iter()
            .filter(|r| r.kind == c.kind && r.kind != "checkpoint")
            .filter(|r| same_project(r.project.as_deref(), c.project.as_deref()))
            .find(|r| near_duplicate(&c.text, &r.text));
        if let Some(r) = near
            && c.key.is_none()
            && c.supersedes.is_none()
        {
            if !review {
                self.confirm_locked(r, &input.source)?;
            }
            return Ok(MemOutcome::Duplicate { id: r.id.clone() });
        }
        let target = match (&c.supersedes, &c.key) {
            (Some(id), _) => {
                let t = rows.iter().find(|r| &r.id == id);
                if t.is_none() {
                    let elsewhere = self
                        .idx()
                        .memory_by_id(id)?
                        .into_iter()
                        .any(|r| visible(&r.path));
                    return Err(AppError::BadRequest(if elsewhere {
                        format!("^{id} is in another topic — remember the new fact in that topic")
                    } else {
                        format!("no active memory ^{id} in this topic")
                    }));
                }
                t.cloned()
            }
            (None, Some(k)) => rows
                .iter()
                .filter(|r| {
                    r.key.as_deref() == Some(k.as_str())
                        && same_project(r.project.as_deref(), c.project.as_deref())
                })
                .max_by_key(|r| r.seq)
                .cloned(),
            (None, None) => None,
        };
        if target.is_none() && !checked && !review && conflict_prone(c.kind) {
            let similar = rows
                .iter()
                .filter(|r| r.kind == c.kind)
                .filter(|r| same_project(r.project.as_deref(), c.project.as_deref()))
                .map(|r| (r, similarity(&mine, &stems(&r.text))))
                .filter(|(_, s)| *s >= 0.6)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((r, _)) = similar {
                drop(_w);
                return queue("conflict", Some(r.id.clone()));
            }
        }
        if review {
            drop(_w);
            return queue("review", target.map(|t| t.id));
        }
        let id = self.new_memory_id()?;
        let who = input
            .source
            .strip_prefix("mcp:")
            .unwrap_or(&input.source)
            .to_string();
        // A replacement inherits what it replaces unless it says otherwise.
        let key = c
            .key
            .clone()
            .or_else(|| target.as_ref().and_then(|t| t.key.clone()));
        let project = c
            .project
            .clone()
            .or_else(|| target.as_ref().and_then(|t| t.project.clone()));
        let line = new_line(
            &id,
            &c.text,
            &input.tags,
            &who,
            c.kind,
            key.as_deref(),
            project.as_deref(),
            c.until.as_deref(),
            target.as_ref().map(|t| t.id.as_str()),
        );
        let content = if self.vault.exists(&path) {
            self.vault.read(&path)?
        } else {
            match person {
                // Who they are to the user; facts the user said go in as lines,
                // the AI's guesses wait in Review (kind inference).
                Some(p) => format!(
                    "---\nkind: person\naliases: []\ntags: [memory, person]\n---\n# {p}\n\n"
                ),
                None => {
                    let title = topic.as_deref().unwrap_or("Inbox");
                    format!("---\ntags: [memory]\n---\n# {title}\n\n")
                }
            }
        };
        let mut new = content.clone();
        if let Some(t) = &target {
            // Move the old record under History, marked with what replaced it.
            let recs = parse(&path, &content);
            let old = recs
                .iter()
                .find(|r| r.id == t.id && r.raw == t.raw)
                .ok_or_else(|| {
                    AppError::Conflict("the memory changed meanwhile — try again".into())
                })?;
            let mut moved = old.clone();
            moved.fields.push(format!("superseded by ^{id}"));
            let mut lines: Vec<&str> = content.split('\n').collect();
            lines.remove(old.line - 1);
            new = insert_history(&lines.join("\n"), &render(&moved));
        }
        new = insert_active(&new, &line);
        self.persist(&path, &new, &input.source)?;
        Ok(MemOutcome::Saved {
            id,
            path,
            replaced: target.map(|t| t.id),
        })
    }
}

/// `content` with line `n` (1-based) replaced.
fn replace_line(content: &str, n: usize, line: &str) -> String {
    let mut lines: Vec<&str> = content.split('\n').collect();
    if let Some(l) = lines.get_mut(n - 1) {
        *l = line;
    }
    lines.join("\n")
}

// ---------------------------------------------------------------- retrieval

/// What `memory_overview` was asked for.
#[derive(Debug, Default, Clone)]
pub struct Fetch {
    pub topic: Option<String>,
    pub project: Option<String>,
    pub query: Option<String>,
    pub since: Option<String>,
    pub budget: usize,
    pub limit: usize,
    pub history: bool,
    /// One record with its provenance and replacement chain.
    pub id: Option<String>,
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Effective status: an active record past its `until` date is expired.
fn status_of(r: &Row, today: &str) -> String {
    if r.status == "active" && r.until.as_deref().is_some_and(|u| u < today) {
        "expired".into()
    } else {
        r.status.clone()
    }
}

fn topic_stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

fn age_days(date: Option<&str>) -> f32 {
    date.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .map(|d| (chrono::Local::now().date_naive() - d).num_days().max(0) as f32)
        .unwrap_or(365.0)
}

/// Retrieval score: importance + query relevance + project match + recency +
/// source trust. Rules and preferences don't age.
fn score(r: &Row, rel: f32, project_hit: bool) -> f32 {
    let mut s = importance(&r.kind) as f32 + 60.0 * rel;
    if project_hit {
        s += 15.0;
    }
    // A confirmation counts as fresh as a new write.
    let last = match (&r.date, &r.confirmed) {
        (Some(d), Some(c)) => Some(d.max(c).as_str()),
        (d, c) => d.as_deref().or(c.as_deref()),
    };
    let age = age_days(last);
    if timeless(&r.kind) {
        s += 10.0;
    } else {
        s += 10.0 * (-age / 90.0).exp();
        if r.kind == "temp" && age > 30.0 {
            s -= 20.0;
        }
    }
    if matches!(r.who.as_deref(), Some("web" | "user")) {
        s += 5.0; // written by the user in the app
    }
    s
}

fn line_for(r: &Row, status: &str, asked_project: Option<&str>) -> String {
    let mut s = format!("^{}", r.id);
    if r.kind != "fact" {
        let _ = write!(s, " {}", r.kind);
    }
    if status != "active" {
        let _ = write!(s, " ({status})");
    }
    if let Some(p) = &r.project
        && asked_project.is_none_or(|a| fold(a) != fold(p))
    {
        let _ = write!(s, " @{p}");
    }
    if let Some(d) = &r.date {
        let _ = write!(s, " {d}");
    }
    let _ = write!(s, ": {}", r.text);
    s
}

/// Packs lines into `budget` tokens and `limit` lines. A first line that alone is
/// too long is cut at a sentence/word boundary; later ones that don't fit are
/// skipped and counted. Returns (lines, skipped).
pub fn pack(lines: Vec<String>, budget: usize, limit: usize, used: usize) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    let mut spent = used;
    let mut skipped = 0;
    for l in lines {
        if out.len() >= limit {
            skipped += 1;
            continue;
        }
        let t = est_tokens(&l) + 1;
        if spent + t <= budget {
            spent += t;
            out.push(l);
        } else if out.is_empty() && budget > spent + 8 {
            let c = clip_tokens(&l, budget - spent - 1);
            spent += est_tokens(&c) + 1;
            out.push(c);
        } else {
            skipped += 1;
        }
    }
    (out, skipped)
}

impl App {
    /// Hash binding a `since` cursor to what this connection may see and to the
    /// topic/project it was taken for. Any permission change invalidates it.
    fn cursor_tag(&self, v: &AiView, epoch: &str, f: &Fetch) -> String {
        let prefix = self.idx().memory_prefix().to_string();
        let ignore = std::fs::read_to_string(self.vault.root().join(crate::features::IGNORE_FILE))
            .unwrap_or_default();
        let mut private = v.private_under(&prefix);
        private.sort();
        let mut folders = v.scope.folders.clone();
        folders.sort();
        let h = Sha256::digest(
            format!(
                "{epoch}\n{}\n{}\n{ignore}\n{}\n{}\n{}",
                folders.join("|"),
                v.scope.read_only,
                private.join("|"),
                f.topic.as_deref().map(fold).unwrap_or_default(),
                f.project.as_deref().map(fold).unwrap_or_default(),
            )
            .as_bytes(),
        );
        hex::encode(&h[..2])
    }

    /// Parses `"<seq>-<tag>"`; None when it belongs to another scope/epoch or is
    /// too old to answer incrementally.
    fn valid_cursor(&self, v: &AiView, f: &Fetch) -> AResult<Option<i64>> {
        let Some(c) = f.since.as_deref() else {
            return Ok(None);
        };
        let (epoch, max, floor) = self.idx().memory_state()?;
        let Some((n, tag)) = c.trim().split_once('-') else {
            return Ok(None);
        };
        let Ok(n) = n.parse::<i64>() else {
            return Ok(None);
        };
        if tag != self.cursor_tag(v, &epoch, f) || n > max || n < floor {
            return Ok(None);
        }
        Ok(Some(n))
    }

    fn rev(&self, v: &AiView, seq: i64, f: &Fetch) -> AResult<String> {
        let (epoch, ..) = self.idx().memory_state()?;
        Ok(format!("{seq}-{}", self.cursor_tag(v, &epoch, f)))
    }

    /// Projects named by any record: a topic note with one of these names is a
    /// project, others (Preferences, People…) are global.
    fn known_projects(rows: &[Row]) -> HashSet<String> {
        rows.iter()
            .filter_map(|r| r.project.as_deref())
            .map(fold)
            .collect()
    }

    /// Does `r` belong to the requested topic/project? Returns (in scope, project hit).
    fn in_scope(
        r: &Row,
        f: &Fetch,
        topic_path: Option<&str>,
        projects: &HashSet<String>,
        status: &str,
    ) -> (bool, bool) {
        if topic_path.is_some_and(|t| r.path != t) {
            return (false, false);
        }
        let Some(p) = f.project.as_deref().map(fold) else {
            return (true, false);
        };
        let stem = fold(topic_stem(&r.path));
        let hit = r.project.as_deref().map(fold).as_deref() == Some(p.as_str())
            || (r.project.is_none() && stem == p);
        if hit {
            return (true, true);
        }
        // Another project's record never leaks into this one.
        if r.project.is_some() || projects.contains(&stem) {
            return (false, false);
        }
        // Global records: with a query they compete on relevance; without one only
        // the user's standing rules and preferences come along.
        let ok = f.query.is_some()
            || (status == "active"
                && matches!(r.kind.as_str(), "rule" | "preference" | "correction"));
        (ok, false)
    }

    /// The ~100-token start-of-conversation index (`memory_overview` with no
    /// arguments). With `since`, `{}` when nothing visible changed.
    pub fn memory_index(&self, v: &AiView, since: Option<&str>) -> AResult<String> {
        let f = Fetch {
            since: since.map(String::from),
            ..Default::default()
        };
        let rows: Vec<Row> = self
            .idx()
            .memory_rows()?
            .into_iter()
            .filter(|r| v.can_read(&r.path))
            .collect();
        let gone_max = self
            .idx()
            .memory_gone_since(0)?
            .into_iter()
            .filter(|g| !g.private && v.can_read(&g.path))
            .map(|g| g.seq)
            .max()
            .unwrap_or(0);
        let max = rows.iter().map(|r| r.seq).max().unwrap_or(0).max(gone_max);
        if let Some(n) = self.valid_cursor(v, &f)?
            && n >= max
        {
            return Ok("{}".into());
        }
        let prefix = self.idx().memory_prefix().to_string();
        // Topics, most recently changed first.
        let notes = self
            .idx()
            .list(Some(prefix.trim_end_matches('/')), true, 10_000)?;
        let mut topics: Vec<String> = notes
            .iter()
            .filter(|m| v.can_read(&m.path))
            .map(|m| topic_stem(&m.path).to_string())
            .collect();
        let more = topics.len().saturating_sub(20);
        topics.truncate(20);
        let t = today();
        let active = rows
            .iter()
            .filter(|r| status_of(r, &t) == "active")
            .max_by_key(|r| r.seq)
            .map(|r| {
                r.project
                    .clone()
                    .unwrap_or_else(|| topic_stem(&r.path).to_string())
            });
        let mut o = serde_json::Map::new();
        o.insert("rev".into(), json!(self.rev(v, max, &f)?));
        o.insert("topics".into(), json!(topics));
        if more > 0 {
            o.insert("more_topics".into(), json!(more));
        }
        if let Some(a) = active {
            o.insert("active".into(), json!(a));
        }
        let pending = self.idx().pending_count()?;
        if pending > 0 {
            o.insert("pending".into(), json!(pending));
        }
        if v.can_open("MEMORY.md") && self.vault.exists("MEMORY.md") {
            o.insert("guide".into(), json!("MEMORY.md"));
        }
        if v.scope.read_only {
            o.insert("read_only".into(), json!(true));
        }
        Ok(Value::Object(o).to_string())
    }

    /// Ranked records for a topic, project and/or query, within the token budget.
    /// With a valid `since`, only what changed after it (`{}` when nothing did).
    pub fn memory_fetch(&self, v: &AiView, f: &Fetch) -> AResult<String> {
        if let Some(id) = f.id.as_deref() {
            return self.memory_provenance(v, id);
        }
        let t = today();
        let topic_path = f
            .topic
            .as_deref()
            .map(|tp| self.resolve_topic_path(Some(tp)));
        let all = self.idx().memory_rows()?;
        let projects = Self::known_projects(&all);
        let scoped = f.topic.is_some() || f.project.is_some();
        // Every visible record in scope, whatever its status (for `since` and rev).
        let rows: Vec<(Row, String, bool)> = all
            .into_iter()
            .filter(|r| v.can_read(&r.path))
            .filter_map(|r| {
                let st = status_of(&r, &t);
                let (ok, hit) = Self::in_scope(&r, f, topic_path.as_deref(), &projects, &st);
                ok.then_some((r, st, hit))
            })
            .collect();
        let live: HashSet<&str> = rows.iter().map(|(r, ..)| r.id.as_str()).collect();
        let gone: Vec<Gone> = self
            .idx()
            .memory_gone_since(0)?
            .into_iter()
            .filter(|g| !g.private && v.can_read(&g.path) && !live.contains(g.id.as_str()))
            .filter(|g| topic_path.as_deref().is_none_or(|tp| g.path == tp))
            .filter(|g| {
                f.project.as_deref().is_none_or(|p| {
                    g.project.as_deref().map(fold).as_deref() == Some(fold(p).as_str())
                        || (g.project.is_none() && fold(topic_stem(&g.path)) == fold(p))
                })
            })
            .collect();
        let max = rows
            .iter()
            .map(|(r, ..)| r.seq)
            .chain(gone.iter().map(|g| g.seq))
            .max()
            .unwrap_or(0);

        // Incremental read.
        let cursor = if scoped && f.query.is_none() {
            self.valid_cursor(v, f)?
        } else {
            None
        };
        if let Some(n) = cursor {
            let mut changes: Vec<(i64, String)> = rows
                .iter()
                .filter(|(r, ..)| r.seq > n)
                .map(|(r, st, _)| {
                    let l = if st == "active" {
                        format!("+{}", line_for(r, st, f.project.as_deref()))
                    } else {
                        format!("-^{} {st}", r.id)
                    };
                    (r.seq, l)
                })
                .chain(
                    gone.iter()
                        .filter(|g| g.seq > n)
                        .map(|g| (g.seq, format!("-^{} removed", g.id))),
                )
                .collect();
            if changes.is_empty() {
                return Ok("{}".into());
            }
            changes.sort_by_key(|c| c.0);
            // In seq order; when the budget cuts the list, the cursor stops at
            // the last change sent, so the next read continues from there.
            let mut out = Vec::new();
            let mut spent = 8;
            let mut last = n;
            for (seq, l) in &changes {
                let tk = est_tokens(l) + 1;
                if spent + tk > f.budget && !out.is_empty() {
                    break;
                }
                spent += tk;
                out.push(clip_tokens(l, f.budget.saturating_sub(8)));
                last = *seq;
            }
            let rest = changes.iter().filter(|c| c.0 > last).count();
            let rev = if rest > 0 { last } else { max };
            let mut s = format!("rev {}\n{}", self.rev(v, rev, f)?, out.join("\n"));
            if rest > 0 {
                let _ = write!(s, "\n+{rest} more: read again with this rev");
            }
            return Ok(s);
        }

        // Full read.
        let groups = self.synonym_groups(v);
        let qstems = f
            .query
            .as_deref()
            .map(|q| with_synonyms(stems(q), &groups, true))
            .filter(|q| !q.is_empty());
        let aliases = if qstems.is_some() {
            self.idx().memory_aliases()?
        } else {
            HashMap::new()
        };
        // The project's latest checkpoint opens a scoped read without a query:
        // it is where the last session stopped.
        let pinned = (scoped && qstems.is_none())
            .then(|| {
                rows.iter()
                    .filter(|(r, st, _)| r.kind == "checkpoint" && st == "active")
                    .max_by_key(|(r, ..)| r.seq)
                    .map(|(r, ..)| r.id.clone())
            })
            .flatten();
        let mut ranked: Vec<(f32, &Row, &str)> = rows
            .iter()
            .filter(|(_, st, _)| f.history || st == "active")
            .filter_map(|(r, st, hit)| {
                let rel = match &qstems {
                    Some(q) => {
                        let mut words = stems(&r.text);
                        if let Some(k) = &r.key {
                            words.extend(stems(&k.replace(['_', '.', '-'], " ")));
                        }
                        if let Some(p) = &r.project {
                            words.extend(stems(p));
                        }
                        words.extend(stems(topic_stem(&r.path)));
                        for a in aliases.get(&r.path).into_iter().flatten() {
                            words.extend(stems(a));
                        }
                        let words = with_synonyms(words, &groups, false);
                        let m = q.iter().filter(|w| words.contains(*w)).count() as f32;
                        if m == 0.0 {
                            return None; // important but unrelated: stays out
                        }
                        m / q.len() as f32
                    }
                    None => 0.0,
                };
                let mut s = score(r, rel, *hit);
                if st != "active" {
                    s -= 50.0;
                }
                if pinned.as_deref() == Some(r.id.as_str()) {
                    s += 1000.0;
                }
                Some((s, r, st.as_str()))
            })
            .collect();
        if ranked.is_empty()
            && let Some(q) = f.query.as_deref()
        {
            // No word matched: notes found by meaning (when semantic search is on)
            // lend their facts, most important first.
            for p in self.semantic_memory_paths(v, q) {
                ranked.extend(
                    rows.iter()
                        .filter(|(r, st, _)| r.path == p && (f.history || st == "active"))
                        .map(|(r, st, hit)| (score(r, 0.0, *hit), r, st.as_str())),
                );
                if !ranked.is_empty() {
                    break;
                }
            }
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.seq.cmp(&a.1.seq)));
        let header = scoped.then(|| self.rev(v, max, f)).transpose()?;
        if ranked.is_empty() {
            return Ok(match header {
                Some(h) => format!("rev {h}\n(no memory here yet)"),
                None => "No memory matches.".into(),
            });
        }
        let lines: Vec<String> = ranked
            .iter()
            .map(|(_, r, st)| line_for(r, st, f.project.as_deref()))
            .collect();
        let head = header.as_ref().map(|h| format!("rev {h}"));
        let used = head.as_deref().map(est_tokens).unwrap_or(0) + 6;
        let (picked, skipped) = pack(lines, f.budget, f.limit, used);
        // What was shown, for "often shown, never confirmed" in review.
        let shown: Vec<&str> = picked
            .iter()
            .filter_map(|l| l.strip_prefix('^')?.split(' ').next())
            .collect();
        self.idx().memory_served(&shown)?;
        let mut s = String::new();
        if let Some(h) = head {
            s.push_str(&h);
            s.push('\n');
        }
        s.push_str(&picked.join("\n"));
        if skipped > 0 {
            let _ = write!(s, "\n+{skipped} more");
        }
        Ok(s)
    }
}

/// A fact shown this many times without ever being confirmed is listed in review.
const OFTEN_SHOWN: i64 = 10;

/// Names of the synonym note at the vault root.
const SYNONYM_NOTES: &[&str] = &["Synonyms.md", "Sözlük.md", "Sozluk.md"];

/// Adds a group token (`§<n>`) for every synonym group one of whose phrases is
/// fully present. For a query (`replace`), the phrase's own words are replaced
/// by the group token, so "kimlik doğrulama" and "auth" count as one term.
fn with_synonyms(
    mut words: HashSet<String>,
    groups: &[Vec<HashSet<String>>],
    replace: bool,
) -> HashSet<String> {
    for (i, g) in groups.iter().enumerate() {
        if let Some(ph) = g.iter().find(|ph| !ph.is_empty() && ph.is_subset(&words)) {
            if replace {
                let ph = ph.clone();
                words.retain(|w| !ph.contains(w));
            }
            words.insert(format!("§{i}"));
        }
    }
    words
}

/// Parses `- auth = kimlik doğrulama = login` lines into groups of phrase stems.
pub fn parse_synonyms(content: &str) -> Vec<Vec<HashSet<String>>> {
    content
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let body = l.strip_prefix("- ").or_else(|| l.strip_prefix("* "))?;
            let g: Vec<HashSet<String>> = body
                .split('=')
                .map(stems)
                .filter(|s| !s.is_empty())
                .collect();
            (g.len() >= 2).then_some(g)
        })
        .collect()
}

/// Why an active record may no longer hold (None: it is fine).
fn stale_reason(r: &Row, today: &str) -> Option<&'static str> {
    if status_of(r, today) == "expired" {
        return Some("expired");
    }
    let last = match (&r.date, &r.confirmed) {
        (Some(d), Some(c)) => Some(d.max(c).as_str()),
        (d, c) => d.as_deref().or(c.as_deref()),
    };
    let age = last.map(|d| age_days(Some(d)))?;
    match r.kind.as_str() {
        "temp" if age > 30.0 => Some("temporary, over 30 days old"),
        "checkpoint" if age > 60.0 => Some("checkpoint over 60 days old"),
        "wip" if age > 90.0 => Some("unfinished work, not confirmed for 90 days"),
        k if !timeless(k) && k != "checkpoint" && age > 365.0 => Some("not confirmed for a year"),
        _ => None,
    }
}

impl App {
    /// Synonym groups from `Synonyms.md` / `Sözlük.md` at the vault root (when
    /// this connection may read it).
    fn synonym_groups(&self, v: &AiView) -> Vec<Vec<HashSet<String>>> {
        SYNONYM_NOTES
            .iter()
            .filter(|n| v.can_open(n))
            .find_map(|n| self.vault.read(n).ok())
            .map(|c| parse_synonyms(&c))
            .unwrap_or_default()
    }

    /// Active facts that may be out of date: expired, old temporary notes,
    /// checkpoints and unfinished work, and facts unconfirmed for a year.
    /// Rules, corrections, preferences and goals never go stale by age.
    pub fn memory_stale(&self, view: Option<&AiView>, limit: usize) -> AResult<Vec<Value>> {
        let t = today();
        let served = self.idx().memory_usage()?;
        let mut out: Vec<(String, Value)> = self
            .idx()
            .memory_rows()?
            .into_iter()
            .filter(|r| r.status == "active" && view.is_none_or(|v| v.can_read(&r.path)))
            .filter_map(|r| {
                let why = stale_reason(&r, &t).map(String::from).or_else(|| {
                    // Shown again and again but never confirmed or rewritten: worth a look.
                    let n = *served.get(&r.id)?;
                    (n >= OFTEN_SHOWN
                        && r.confirmed.is_none()
                        && age_days(r.date.as_deref()) > 30.0)
                        .then(|| format!("shown {n} times, never confirmed"))
                })?;
                let when = r.confirmed.clone().or(r.date.clone()).unwrap_or_default();
                Some((
                    when,
                    json!({"id": r.id, "path": r.path, "kind": r.kind, "text": r.text,
                           "date": r.date, "confirmed": r.confirmed, "reason": why}),
                ))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out.into_iter().take(limit).map(|x| x.1).collect())
    }

    /// Memory notes semantic search ranks for `q`, best first (empty when
    /// semantic search is off or fails — the read then simply has no result).
    fn semantic_memory_paths(&self, v: &AiView, q: &str) -> Vec<String> {
        if !self.semantic_enabled() {
            return Vec::new();
        }
        let prefix = self.idx().memory_prefix().trim_end_matches('/').to_string();
        let query = format!("path:{prefix} {q}");
        let mut out: Vec<String> = Vec::new();
        if let Ok(r) = self.search(&query, 5, "semantic") {
            for h in r.hits {
                if h.semantic && v.can_read(&h.path) && !out.contains(&h.path) {
                    out.push(h.path);
                }
            }
        }
        out
    }

    /// One record in full: where it is, who wrote it when, when it was last
    /// confirmed, and what it replaced or was replaced by.
    pub fn memory_provenance(&self, v: &AiView, id: &str) -> AResult<String> {
        let id = id.trim().trim_start_matches('^');
        let find = |id: &str| -> AResult<Option<(Row, Record)>> {
            let Some(row) = self
                .idx()
                .memory_by_id(id)?
                .into_iter()
                .find(|r| v.can_read(&r.path))
            else {
                return Ok(None);
            };
            let rec = parse(&row.path, &row.raw).into_iter().next();
            Ok(rec.map(|rec| (row, rec)))
        };
        let Some((row, rec)) = find(id)? else {
            return Err(AppError::NotFound(format!("no memory ^{id}")));
        };
        let t = today();
        let mut s = format!(
            "^{} {} · {} · {}\n",
            row.id,
            row.kind,
            status_of(&row, &t),
            row.path
        );
        let mut meta = Vec::new();
        match (&row.who, &row.date) {
            (Some(w), Some(d)) => meta.push(format!("by {w} {d}")),
            (None, Some(d)) => meta.push(d.clone()),
            (Some(w), None) => meta.push(format!("by {w}")),
            _ => meta.push("written by hand".into()),
        }
        if let Some(c) = &row.confirmed {
            meta.push(format!("confirmed {c}"));
        }
        if let Some(k) = &row.key {
            meta.push(format!("key={k}"));
        }
        if let Some(p) = &row.project {
            meta.push(format!("project={p}"));
        }
        if let Some(u) = &row.until {
            meta.push(format!("until {u}"));
        }
        if let Some(a) = rec.fields.iter().find(|f| f.starts_with("archived")) {
            meta.push(a.clone());
        }
        let _ = writeln!(s, "{}\n{}", meta.join(" · "), row.text);
        // Walk the chain both ways (bounded, and safe against loops).
        let mut seen: HashSet<String> = HashSet::from([row.id.clone()]);
        let mut next = rec.superseded_by.clone();
        while let Some(n) = next.take() {
            if !seen.insert(n.clone()) || seen.len() > 12 {
                break;
            }
            match find(&n)? {
                Some((r2, rec2)) => {
                    let _ = writeln!(
                        s,
                        "replaced by ^{} ({}): {}",
                        r2.id,
                        r2.date.as_deref().unwrap_or("?"),
                        r2.text
                    );
                    next = rec2.superseded_by;
                }
                None => break,
            }
        }
        let mut prev = rec.supersedes.clone();
        while let Some(p) = prev.take() {
            if !seen.insert(p.clone()) || seen.len() > 12 {
                break;
            }
            match find(&p)? {
                Some((r2, rec2)) => {
                    let _ = writeln!(
                        s,
                        "replaces ^{} ({}{}): {}",
                        r2.id,
                        r2.date.as_deref().unwrap_or("?"),
                        r2.who
                            .as_deref()
                            .map(|w| format!(", {w}"))
                            .unwrap_or_default(),
                        r2.text
                    );
                    prev = rec2.supersedes;
                }
                None => break,
            }
        }
        Ok(s.trim_end().to_string())
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_old_and_new_lines() {
        let c = "---\ntags: [memory]\n---\n# Linux\n\n- Fish shell kullanır\n- Oracle 1 GB RAM — _2026-11-01, claude_code_\n- Arch kullanır — _2026-12-16, claude · preference · key=os_ ^m1a2b3c\n- [ ] görev\n\n```\n- kod\n```\n\n## Geçmiş\n\n- Ubuntu kullanır — _2026-01-01, gemini · preference · key=os · superseded by ^m1a2b3c_ ^m000001\n";
        let r = parse("Memory/Linux.md", c);
        assert_eq!(r.len(), 4);
        assert_eq!(r[0].text, "Fish shell kullanır");
        assert!(!r[0].stamped && r[0].id.starts_with('l'));
        assert_eq!(r[1].date.as_deref(), Some("2026-11-01"));
        assert_eq!(r[1].who.as_deref(), Some("claude_code"));
        assert_eq!(r[1].text, "Oracle 1 GB RAM");
        assert_eq!(
            (
                r[2].id.as_str(),
                r[2].kind,
                r[2].key.as_deref(),
                r[2].status
            ),
            ("m1a2b3c", "preference", Some("os"), "active")
        );
        assert_eq!(r[3].status, "superseded");
        assert_eq!(r[3].superseded_by.as_deref(), Some("m1a2b3c"));
        // A record renders back to the same line.
        assert_eq!(render(&r[2]), r[2].raw);
        assert_eq!(render(&r[3]), r[3].raw);
    }

    #[test]
    fn legacy_ids_are_stable_and_unique() {
        let c = "- aynı bilgi\n- aynı bilgi\n";
        let a = parse("Memory/X.md", c);
        let b = parse("Memory/X.md", c);
        assert_eq!(a[0].id, b[0].id);
        assert_ne!(a[0].id, a[1].id);
    }

    #[test]
    fn plain_italic_is_not_a_stamp() {
        let r = parse("Memory/X.md", "- Not — _önemli_\n");
        assert_eq!(r[0].text, "Not — _önemli_");
        assert!(!r[0].stamped);
    }

    #[test]
    fn kinds_and_aliases() {
        assert_eq!(parse_kind("Karar"), Some("decision"));
        assert_eq!(parse_kind("düzeltme"), Some("correction"));
        assert_eq!(parse_kind("preference"), Some("preference"));
        assert_eq!(parse_kind("xyz"), None);
        assert!(importance("rule") > importance("decision"));
        assert!(importance("decision") > importance("correction"));
        assert!(importance("fact") > importance("checkpoint"));
    }

    #[test]
    fn fingerprint_ignores_case_accents_tags() {
        assert_eq!(
            fingerprint("Backend Rust ile yazılacak. #mindcrab"),
            fingerprint("backend rust ile yazilacak")
        );
        assert_ne!(fingerprint("Rust"), fingerprint("Go"));
    }

    #[test]
    fn secrets_are_detected() {
        for s in [
            "api key: sk-abcdefghijklmnopqrstuvwx1234",
            "parola: hunter2xyz",
            "token=abcd1234efgh",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "kart 4111 1111 1111 1111",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
        ] {
            assert!(looks_secret(s), "{s}");
        }
        for s in [
            "Arch Linux kullanır",
            "Telefon numarası istemez",
            "Port 3436 açık",
            "Sipariş 1234 5678 9012 3456 değil",
        ] {
            assert!(!looks_secret(s), "{s}");
        }
    }

    #[test]
    fn token_estimate_and_clip() {
        assert!(est_tokens("hello world") >= 3);
        assert!(est_tokens("şğüöçı") > est_tokens("sguoci"));
        let long = "Birinci cümle burada. İkinci cümle biraz daha uzun ve devam ediyor. Üçüncü.";
        let c = clip_tokens(long, 10);
        assert!(c.ends_with('…'));
        assert!(est_tokens(&c) <= 11);
        assert_eq!(clip_tokens("kısa", 10), "kısa");
    }

    #[test]
    fn insert_keeps_history_last() {
        let c = "# T\n\n- a ^m1\n\n## History\n\n- old ^m0\n";
        let s = insert_active(c, "- b ^m2");
        assert_eq!(s, "# T\n\n- a ^m1\n- b ^m2\n\n## History\n\n- old ^m0\n");
        let s = insert_history(&s, "- older ^m9");
        assert_eq!(
            s,
            "# T\n\n- a ^m1\n- b ^m2\n\n## History\n\n- old ^m0\n- older ^m9\n"
        );
        let s = insert_history("# T\n\n- a\n", "- x ^m3");
        assert_eq!(s, "# T\n\n- a\n\n## History\n\n- x ^m3\n");
        assert_eq!(insert_active("# T\n", "- x"), "# T\n\n- x\n");
        assert_eq!(insert_active("# T\n\n- a\n", "- x"), "# T\n\n- a\n- x\n");
    }

    #[test]
    fn pack_respects_budget_and_limit() {
        let lines: Vec<String> = (0..10)
            .map(|i| format!("line number {i} with some words"))
            .collect();
        let (p, skipped) = pack(lines.clone(), 1000, 3, 0);
        assert_eq!((p.len(), skipped), (3, 7));
        let (p, _) = pack(lines.clone(), 30, 10, 0);
        let total: usize = p.iter().map(|l| est_tokens(l) + 1).sum();
        assert!(total <= 30 && !p.is_empty());
        let (p, _) = pack(vec!["word ".repeat(200)], 40, 5, 0);
        assert!(p[0].ends_with('…') && est_tokens(&p[0]) <= 40);
    }
}
