//! Checkbox tasks in Obsidian Tasks syntax, as the server reads them:
//! `- [ ] Pay rent 📅 2026-12-01 ⏳ 2026-11-28 ⏫`, `- [x] done ✅ 2026-11-21`,
//! plus `due:2026-12-01` and `[due:: 2026-12-01]`. A time of day written in the
//! text (`18.00`, `18:00`, `⏰ 9:30`) gives the task its slot in the day.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    /// 1-based line in the whole file (frontmatter included), as the server counts.
    pub line: u32,
    pub text: String,
    pub raw: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    /// `HH:MM`, from a time written in the task text.
    pub time: Option<String>,
    /// 3 highest … 0 none … -1 low
    pub priority: i32,
}

static TASK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+\[([ xX/-])\]\s+(.*)$").unwrap());
const DATE: &str = r"(\d{4}-\d{2}-\d{2})";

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
static RECUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"🔁[a-zA-Z0-9, !]*").unwrap());
static PRIO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[🔺⏫🔼🔽⏬]\u{FE0F}?").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
/// `18.00`, `18:00`, `9:30` — not part of a longer number or a date like `18.12.2026`.
static TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(^|[^\w.:])([01]?\d|2[0-3])[:.]([0-5]\d)($|[^\d.:]|[.:]\D|[.:]$)").unwrap()
});

fn date_of(re: &Regex, s: &str) -> Option<String> {
    let c = re.captures(s)?;
    c.get(1)
        .or_else(|| c.get(2))
        .map(|m| m.as_str().to_string())
}

pub fn time_of(text: &str) -> Option<String> {
    let c = TIME.captures(text)?;
    let h: u32 = c[2].parse().ok()?;
    Some(format!("{h:02}:{}", &c[3]))
}

fn split_frontmatter_lines(content: &str) -> usize {
    let mut lines = content.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return 0;
    }
    for (i, l) in lines.enumerate() {
        let l = l.trim_end();
        if l == "---" || l == "..." {
            return i + 2;
        }
    }
    0
}

pub fn parse(content: &str) -> Vec<Task> {
    let mut out = Vec::new();
    let mut fence = false;
    let skip = split_frontmatter_lines(content);
    for (i, line) in content.lines().enumerate().skip(skip) {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let Some(c) = TASK.captures(line) else {
            continue;
        };
        let body = c[2].to_string();
        if body.trim().is_empty() {
            continue;
        }
        let priority = if body.contains('🔺') {
            3
        } else if body.contains('⏫') {
            2
        } else if body.contains('🔼') {
            1
        } else if body.contains('🔽') || body.contains('⏬') {
            -1
        } else {
            0
        };
        let mut text = body.clone();
        for re in [&*DUE, &*SCHED, &*DONE, &*START, &*RECUR, &*PRIO] {
            text = re.replace_all(&text, "").into_owned();
        }
        let text = SPACES.replace_all(text.trim(), " ").into_owned();
        out.push(Task {
            line: (i + 1) as u32,
            time: time_of(&text),
            text,
            raw: line.trim_end_matches('\r').to_string(),
            done: matches!(&c[1], "x" | "X" | "-"),
            due: date_of(&DUE, &body),
            scheduled: date_of(&SCHED, &body),
            priority,
        });
    }
    out
}

/// Same edit the server makes on `POST /api/tasks/toggle`, so the device shows the
/// result before the server has it.
pub fn toggle(content: &str, line: u32, raw: &str, today: &str) -> Option<String> {
    let mut lines: Vec<String> = content.split('\n').map(str::to_string).collect();
    let idx = (line as usize).checked_sub(1)?;
    let cur = lines.get(idx)?.trim_end_matches('\r').to_string();
    if cur != raw.trim_end_matches('\r') {
        return None;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dates_time_priority() {
        let t = parse(
            "---\ntags: [a]\n---\n- [ ] Cuma 18 Ara, 18.00: Deadlift 3×5 📅 2026-12-18 ⏫\n- [x] ok ✅ 2026-12-01\n```\n- [ ] no\n```\n",
        );
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].line, 4);
        assert_eq!(t[0].due.as_deref(), Some("2026-12-18"));
        assert_eq!(t[0].time.as_deref(), Some("18:00"));
        assert_eq!(t[0].priority, 2);
        assert_eq!(t[0].text, "Cuma 18 Ara, 18.00: Deadlift 3×5");
        assert!(t[1].done);
    }

    #[test]
    fn time_rules() {
        assert_eq!(time_of("toplantı 9:30"), Some("09:30".into()));
        assert_eq!(time_of("18.12.2026 günü"), None);
        assert_eq!(time_of("3×10 set"), None);
        assert_eq!(time_of("saat 14.00."), Some("14:00".into()));
        assert_eq!(time_of("v1.25 sürüm"), None);
    }

    #[test]
    fn toggles_like_server() {
        let c = "# A\n- [ ] x 📅 2026-12-18\n";
        let n = toggle(c, 2, "- [ ] x 📅 2026-12-18", "2026-12-16").unwrap();
        assert_eq!(n, "# A\n- [x] x 📅 2026-12-18 ✅ 2026-12-16\n");
        let back = toggle(&n, 2, "- [x] x 📅 2026-12-18 ✅ 2026-12-16", "2026-12-16").unwrap();
        assert_eq!(back, "# A\n- [ ] x 📅 2026-12-18\n");
        assert!(toggle(c, 2, "- [ ] other", "2026-12-16").is_none());
    }
}
