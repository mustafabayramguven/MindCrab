//! Habits and the chain ("zinciri kırma"), kept as an append-only log in one vault
//! note, `DayCrab/Habits.md`, so the server, the web and Obsidian keep plain Markdown
//! and two devices never fight over the same line:
//!
//! ```text
//! ## Kayıt
//! - habit su | 💧 Su iç | count 8 | daily | since 2026-12-20
//! - habit kitap | 📖 Kitap oku | check | weekly 3 | since 2026-12-20
//! - habit seker | 🍬 Şeker yok | bad | daily | since 2026-12-20
//! - log 2026-12-20 su +1
//! - log 2026-12-20 kitap done
//! - log 2026-12-20 seker slip
//! - archive kitap
//! ```
//!
//! A later `habit` line with the same id replaces the earlier one (an edit).

use crate::recur;
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const HABITS_PATH: &str = "DayCrab/Habits.md";
pub const LOG_HEADING: &str = "Kayıt";
/// Missed days the chain forgives in each calendar month ("dondurma hakkı").
pub const FREEZES_PER_MONTH: u32 = 2;
pub const MILESTONES: [u32; 4] = [7, 30, 100, 365];

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum HabitKind {
    /// Done or not.
    Check,
    /// Counted towards a daily target ("su 5/8").
    Count,
    /// Something to avoid ("şeker yok"): a day without a slip counts.
    Bad,
}

#[derive(Debug, Clone)]
pub struct HabitDef {
    pub id: String,
    pub name: String,
    pub kind: HabitKind,
    pub target: u32,
    /// 0 = every day, otherwise times per week.
    pub per_week: u32,
    pub since: String,
    pub archived: bool,
    pub order: usize,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitDay {
    pub date: String,
    /// Count habits: the count; check: 1 when done; bad: number of slips.
    pub value: u32,
    pub success: bool,
    /// 0..1 for the heat map (bad habits: 1 when clean).
    pub level: f32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitView {
    pub id: String,
    pub name: String,
    pub kind: HabitKind,
    pub target: u32,
    pub per_week: u32,
    pub since: String,
    /// Today's value and whether today already counts.
    pub today_value: u32,
    pub today_done: bool,
    /// This week's successful days (weekly goals).
    pub week_done: u32,
    /// Days (or weeks for weekly goals) in a row, freezes included.
    pub streak: u32,
    pub best_streak: u32,
    /// Freezes used in the current month, out of [`FREEZES_PER_MONTH`].
    pub freezes_used: u32,
    /// Habit strength 0–100 (Loop-style smoothing; a miss lowers it, never zeroes it).
    pub score: u32,
    /// The last 84 days (12 weeks), oldest first.
    pub history: Vec<HabitDay>,
}

#[derive(Debug, Default)]
pub struct Log {
    pub defs: Vec<HabitDef>,
    /// (habit id, date) → value events in order.
    pub events: HashMap<(String, String), Vec<String>>,
}

pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        let c = match c {
            'ç' | 'Ç' => 'c',
            'ğ' | 'Ğ' => 'g',
            'ı' | 'I' | 'İ' => 'i',
            'ö' | 'Ö' => 'o',
            'ş' | 'Ş' => 's',
            'ü' | 'Ü' => 'u',
            c => c.to_ascii_lowercase(),
        };
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "aliskanlik".into() } else { s }
}

/// Reads the log lines (anywhere in the note; other lines are left alone).
pub fn parse(content: &str) -> Log {
    let mut log = Log::default();
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    for line in content.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) else {
            continue;
        };
        if let Some(def) = rest.strip_prefix("habit ") {
            let parts: Vec<&str> = def.split('|').map(str::trim).collect();
            if parts.len() < 2 || parts[0].is_empty() {
                continue;
            }
            let id = parts[0].to_string();
            let mut d = HabitDef {
                id: id.clone(),
                name: parts[1].to_string(),
                kind: HabitKind::Check,
                target: 1,
                per_week: 0,
                since: String::new(),
                archived: false,
                order: by_id.len(),
            };
            for p in &parts[2..] {
                let mut w = p.split_whitespace();
                match (w.next(), w.next()) {
                    (Some("count"), n) => {
                        d.kind = HabitKind::Count;
                        d.target = n.and_then(|x| x.parse().ok()).unwrap_or(1).max(1);
                    }
                    (Some("check"), _) => d.kind = HabitKind::Check,
                    (Some("bad"), _) => d.kind = HabitKind::Bad,
                    (Some("daily"), _) => d.per_week = 0,
                    (Some("weekly"), n) => {
                        d.per_week = n.and_then(|x| x.parse().ok()).unwrap_or(1).clamp(1, 7)
                    }
                    (Some("since"), Some(s)) => d.since = s.to_string(),
                    _ => {}
                }
            }
            match by_id.get(&id) {
                Some(&i) => {
                    d.order = log.defs[i].order;
                    if d.since.is_empty() {
                        d.since = log.defs[i].since.clone();
                    }
                    log.defs[i] = d;
                }
                None => {
                    by_id.insert(id, log.defs.len());
                    log.defs.push(d);
                }
            }
        } else if let Some(id) = rest.strip_prefix("archive ") {
            if let Some(&i) = by_id.get(id.trim()) {
                log.defs[i].archived = true;
            }
        } else if let Some(ev) = rest.strip_prefix("log ") {
            let mut w = ev.split_whitespace();
            if let (Some(date), Some(id), Some(v)) = (w.next(), w.next(), w.next())
                && recur::date(date).is_some()
            {
                log.events
                    .entry((id.to_string(), date.to_string()))
                    .or_default()
                    .push(v.to_string());
            }
        }
    }
    log
}

/// The value of one day from its events: `+1`, `-1`, `=5`, `done`, `undo`, `slip`, `unslip`.
fn day_value(def: &HabitDef, events: Option<&Vec<String>>) -> u32 {
    let Some(evs) = events else { return 0 };
    let mut v: i64 = 0;
    for e in evs {
        match e.as_str() {
            "done" => v = def.target.max(1) as i64,
            "undo" => v = 0,
            "slip" => v += 1,
            "unslip" => v -= 1,
            s if s.starts_with('=') => v = s[1..].parse().unwrap_or(v),
            s if s.starts_with('+') || s.starts_with('-') => v += s.parse::<i64>().unwrap_or(0),
            _ => {}
        }
        v = v.max(0);
    }
    v as u32
}

fn success(def: &HabitDef, value: u32) -> bool {
    match def.kind {
        HabitKind::Check => value >= 1,
        HabitKind::Count => value >= def.target,
        HabitKind::Bad => value == 0,
    }
}

fn level(def: &HabitDef, value: u32) -> f32 {
    match def.kind {
        HabitKind::Check => (value.min(1)) as f32,
        HabitKind::Count => (value as f32 / def.target.max(1) as f32).min(1.0),
        HabitKind::Bad => {
            if value == 0 {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// The first day that is counted: a mistyped year (0001) must not mean walking through
/// two thousand years of days on every widget update.
pub fn history_start(today: NaiveDate) -> NaiveDate {
    today - Duration::days(3660)
}

fn monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// Consecutive active days ending today (today may still be pending), forgiving up to
/// [`FREEZES_PER_MONTH`] missed days per calendar month. Returns (streak, freezes used
/// this month).
pub fn chain(
    active: &BTreeSet<NaiveDate>,
    today: NaiveDate,
    start: Option<NaiveDate>,
) -> (u32, u32) {
    // Freezes only count when an active day lies beyond them; a gap at the far end of
    // the chain is where it broke, not a freeze.
    let mut used: HashMap<(i32, u32), u32> = HashMap::new();
    let mut gap: Vec<NaiveDate> = Vec::new();
    let mut streak = 0;
    let mut d = if active.contains(&today) {
        today
    } else {
        today - Duration::days(1)
    };
    let earliest = start.unwrap_or_else(|| active.iter().next().copied().unwrap_or(today));
    while d >= earliest {
        if active.contains(&d) {
            for g in gap.drain(..) {
                *used.entry((g.year(), g.month())).or_default() += 1;
            }
            streak += 1;
        } else {
            let key = (d.year(), d.month());
            let pending = gap.iter().filter(|g| (g.year(), g.month()) == key).count() as u32;
            if used.get(&key).copied().unwrap_or(0) + pending >= FREEZES_PER_MONTH {
                break;
            }
            gap.push(d);
        }
        d -= Duration::days(1);
    }
    let this_month = used
        .get(&(today.year(), today.month()))
        .copied()
        .unwrap_or(0);
    (streak, this_month)
}

/// The longest chain in the history (freezes included).
pub fn best_chain(active: &BTreeSet<NaiveDate>, today: NaiveDate) -> u32 {
    let Some(first) = active.iter().next().copied() else {
        return 0;
    };
    let mut best = 0;
    let mut cur = 0;
    let mut used: HashMap<(i32, u32), u32> = HashMap::new();
    let mut d = first;
    while d <= today {
        if active.contains(&d) {
            cur += 1;
            best = best.max(cur);
        } else if d < today {
            let u = used.entry((d.year(), d.month())).or_default();
            if *u < FREEZES_PER_MONTH {
                *u += 1;
            } else {
                cur = 0;
            }
        }
        d += Duration::days(1);
    }
    best
}

/// Weeks in a row that met a weekly goal; the current week counts once it is met and
/// never breaks the chain while it is still running.
fn week_chain(
    def: &HabitDef,
    ok: &dyn Fn(NaiveDate) -> bool,
    today: NaiveDate,
    since: NaiveDate,
) -> (u32, u32, u32) {
    let goal = def.per_week.max(1);
    let count = |mon: NaiveDate| -> u32 {
        (0..7)
            .map(|i| mon + Duration::days(i))
            .filter(|d| *d <= today && ok(*d))
            .count() as u32
    };
    let this = monday(today);
    let week_done = count(this);
    let mut streak = u32::from(week_done >= goal);
    let mut w = this - Duration::weeks(1);
    while w + Duration::days(6) >= since && count(w) >= goal {
        streak += 1;
        w -= Duration::weeks(1);
    }
    // Best: walk forward over all weeks.
    let mut best = 0;
    let mut cur = 0;
    let mut w = monday(since);
    while w <= this {
        if count(w) >= goal {
            cur += 1;
            best = best.max(cur);
        } else if w < this {
            cur = 0;
        }
        w += Duration::weeks(1);
    }
    (streak, best.max(streak), week_done)
}

/// One day of a habit.
pub fn view_day(log: &Log, def: &HabitDef, day: NaiveDate) -> HabitDay {
    let v = day_value(def, log.events.get(&(def.id.clone(), recur::fmt(day))));
    HabitDay {
        date: recur::fmt(day),
        value: v,
        success: success(def, v),
        level: level(def, v),
    }
}

pub fn view(log: &Log, def: &HabitDef, today: NaiveDate) -> HabitView {
    let since = recur::date(&def.since)
        .unwrap_or(today)
        .clamp(history_start(today), today);
    let value = |d: NaiveDate| day_value(def, log.events.get(&(def.id.clone(), recur::fmt(d))));
    let ok = |d: NaiveDate| success(def, value(d));
    let today_value = value(today);
    // Bad habits only count a day as clean once it is over; today is "so far".
    let today_done = success(def, today_value);

    let (streak, best, freezes_used, week_done) = if def.per_week > 0 {
        let (s, b, w) = week_chain(def, &ok, today, since);
        (s, b, 0, w)
    } else {
        let mut active = BTreeSet::new();
        let mut d = since;
        while d <= today {
            if ok(d) && !(def.kind == HabitKind::Bad && d == today) {
                active.insert(d);
            }
            d += Duration::days(1);
        }
        if def.kind == HabitKind::Bad && today_done {
            active.insert(today);
        }
        let (s, used) = chain(&active, today, Some(since));
        let b = best_chain(&active, today).max(s);
        let mon = monday(today);
        let wd = (0..7)
            .map(|i| mon + Duration::days(i))
            .filter(|d| *d <= today && *d >= since && ok(*d))
            .count() as u32;
        (s, b, used, wd)
    };

    // Strength: x per day, multiplier from the frequency (Loop Habit Tracker's formula).
    let freq = if def.per_week > 0 {
        def.per_week as f64 / 7.0
    } else {
        1.0
    };
    let m = 0.5f64.powf(freq.sqrt() / 13.0);
    let mut score = 0.0f64;
    let mut d = since;
    while d <= today {
        let v = value(d);
        let x = match def.kind {
            HabitKind::Count => (v as f64 / def.target.max(1) as f64).min(1.0),
            HabitKind::Check => f64::from(u8::from(v >= 1)),
            HabitKind::Bad => f64::from(u8::from(v == 0)),
        };
        // A weekly goal does not expect every day: a met week counts as full days.
        let x = if def.per_week > 0 && x == 0.0 {
            let mon = monday(d);
            let met = (0..7)
                .map(|i| mon + Duration::days(i))
                .filter(|k| *k <= today && ok(*k))
                .count() as u32
                >= def.per_week;
            if met { 1.0 } else { 0.0 }
        } else {
            x
        };
        score = score * m + (1.0 - m) * x;
        d += Duration::days(1);
    }

    let history = (0..84)
        .rev()
        .map(|back| {
            let d = today - Duration::days(back);
            let v = if d < since { 0 } else { value(d) };
            HabitDay {
                date: recur::fmt(d),
                value: v,
                success: d >= since && success(def, v),
                level: if d < since { 0.0 } else { level(def, v) },
            }
        })
        .collect();

    HabitView {
        id: def.id.clone(),
        name: def.name.clone(),
        kind: def.kind.clone(),
        target: def.target,
        per_week: def.per_week,
        since: recur::fmt(since),
        today_value,
        today_done,
        week_done,
        streak,
        best_streak: best,
        freezes_used,
        score: (score * 100.0).round() as u32,
        history,
    }
}

/// A `- habit …` line.
pub fn def_line(
    id: &str,
    name: &str,
    kind: &HabitKind,
    target: u32,
    per_week: u32,
    since: &str,
) -> String {
    let kind = match kind {
        HabitKind::Check => "check".to_string(),
        HabitKind::Count => format!("count {}", target.max(1)),
        HabitKind::Bad => "bad".to_string(),
    };
    let freq = if per_week == 0 {
        "daily".to_string()
    } else {
        format!("weekly {}", per_week.clamp(1, 7))
    };
    let name = name.replace('|', "/");
    format!(
        "- habit {id} | {} | {kind} | {freq} | since {since}",
        name.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        recur::date(s).unwrap()
    }

    #[test]
    fn chain_forgives_two_days_a_month() {
        let mut a = BTreeSet::new();
        for day in [
            "2026-12-10",
            "2026-12-11",
            "2026-12-13",
            "2026-12-15",
            "2026-12-16",
        ] {
            a.insert(d(day));
        }
        // 12 and 14 missed: two freezes in December, chain 5.
        let (s, used) = chain(&a, d("2026-12-16"), None);
        assert_eq!((s, used), (5, 2));
        // Today not done yet does not break it.
        let (s, _) = chain(&a, d("2026-12-17"), None);
        assert_eq!(s, 5);
        // A third miss in the month (17th) uses the freezes up nearer today, so the
        // chain stops at the 12th: 18, (17), 16, 15, (14), 13 → 4 days.
        a.insert(d("2026-12-18"));
        let (s, used) = chain(&a, d("2026-12-18"), None);
        assert_eq!((s, used), (4, 2));
        // Missing yesterday spends a freeze on it instead: 18, (17), 16, 15.
        let (s, _) = chain(&a, d("2026-12-20"), None);
        assert_eq!(s, 3);
        // Three missed days in a row break it.
        let (s, _) = chain(&a, d("2026-12-22"), None);
        assert_eq!(s, 0);
        // In a fresh month two missed days are bridged.
        let mut b = BTreeSet::new();
        b.insert(d("2027-01-05"));
        let (s, used) = chain(&b, d("2027-01-08"), None);
        assert_eq!((s, used), (1, 2));
    }

    #[test]
    fn habits_from_log() {
        let c = "# Alışkanlıklar\n\n## Kayıt\n\
            - habit su | 💧 Su | count 8 | daily | since 2026-12-18\n\
            - habit kitap | 📖 Kitap | check | weekly 3 | since 2026-12-14\n\
            - habit seker | Şeker yok | bad | daily | since 2026-12-18\n\
            - log 2026-12-18 su =8\n- log 2026-12-19 su =8\n- log 2026-12-20 su +1\n- log 2026-12-20 su +1\n\
            - log 2026-12-15 kitap done\n- log 2026-12-16 kitap done\n- log 2026-12-17 kitap done\n- log 2026-12-20 kitap done\n\
            - log 2026-12-19 seker slip\n";
        let log = parse(c);
        assert_eq!(log.defs.len(), 3);
        let today = d("2026-12-20");
        let su = view(&log, &log.defs[0], today);
        assert_eq!(su.today_value, 2);
        assert!(!su.today_done);
        assert_eq!(su.streak, 2);
        let kitap = view(&log, &log.defs[1], today);
        assert_eq!(kitap.streak, 1); // last week met, this week (Mon 21?) — 2026-12-20 is Sunday
        let seker = view(&log, &log.defs[2], today);
        assert!(seker.today_done);
        assert_eq!(seker.history.len(), 84);
        assert!(seker.score > 0);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Şeker yok!"), "seker-yok");
        assert_eq!(slug("💧 Su iç"), "su-ic");
    }
}
