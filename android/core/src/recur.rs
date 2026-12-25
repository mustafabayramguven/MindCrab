//! Recurring tasks in the Obsidian Tasks syntax (`🔁 every week on Monday`), so the
//! web, the server and Obsidian read the same lines. Only the rules DayCrab writes are
//! understood; anything else is kept on the line and simply not repeated.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

pub const WEEKDAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Unit {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub every: u32,
    pub unit: Unit,
    /// Week rules: the days of the week (empty = same weekday as the base date).
    pub weekdays: Vec<Weekday>,
    /// Month rules: the day of the month (None = same day as the base date).
    pub month_day: Option<u32>,
    /// `when done`: the next date counts from the day it was ticked.
    pub when_done: bool,
}

/// Longest interval understood; with [`date`]'s years it keeps every step in range.
const MAX_EVERY: u32 = 3650;

pub fn date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        // chrono also takes years like 262142, where the next step would overflow.
        .filter(|d| (1..=9999).contains(&d.year()))
}

pub fn fmt(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn weekday_of(name: &str) -> Option<Weekday> {
    let n = name.trim().trim_end_matches(',').to_ascii_lowercase();
    WEEKDAYS_EN
        .iter()
        .position(|w| w.to_ascii_lowercase() == n || w[..3].eq_ignore_ascii_case(&n))
        .map(|i| Weekday::try_from(i as u8).unwrap())
}

fn ordinal(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok().filter(|d| (1..=31).contains(d))
}

/// Parses `every [N] day|week|month|year[s] [on Monday, Friday | on the 1st][, when done]`
/// and `every weekday`. The leading `🔁` is optional.
pub fn parse(rule: &str) -> Option<Rule> {
    let r = rule
        .trim()
        .trim_start_matches('🔁')
        .trim()
        .to_ascii_lowercase();
    let when_done = r.contains("when done");
    let r = r.replace(", when done", "").replace("when done", "");
    let mut words = r.split_whitespace().peekable();
    if words.next()? != "every" {
        return None;
    }
    let mut every = 1;
    if let Some(n) = words.peek().and_then(|w| w.parse::<u32>().ok()) {
        if n > MAX_EVERY {
            return None;
        }
        every = n.max(1);
        words.next();
    }
    let unit_word = words.next()?;
    if unit_word == "weekday" || unit_word == "weekdays" {
        return Some(Rule {
            every: 1,
            unit: Unit::Week,
            weekdays: vec![
                Weekday::Mon,
                Weekday::Tue,
                Weekday::Wed,
                Weekday::Thu,
                Weekday::Fri,
            ],
            month_day: None,
            when_done,
        });
    }
    // `every monday` (short for every week on Monday)
    if let Some(wd) = weekday_of(unit_word) {
        let mut days = vec![wd];
        for w in words {
            if let Some(d) = weekday_of(w) {
                days.push(d);
            }
        }
        return Some(Rule {
            every,
            unit: Unit::Week,
            weekdays: days,
            month_day: None,
            when_done,
        });
    }
    let unit = match unit_word.trim_end_matches('s') {
        "day" => Unit::Day,
        "week" => Unit::Week,
        "month" => Unit::Month,
        "year" => Unit::Year,
        _ => return None,
    };
    let rest: Vec<&str> = words.collect();
    let mut weekdays = Vec::new();
    let mut month_day = None;
    if rest.first() == Some(&"on") {
        for w in &rest[1..] {
            if *w == "the" || *w == "and" {
                continue;
            }
            if let Some(d) = weekday_of(w) {
                weekdays.push(d);
            } else if let Some(n) = ordinal(w) {
                month_day = Some(n);
            } else if *w == "last" {
                month_day = Some(31);
            }
        }
    }
    Some(Rule {
        every,
        unit,
        weekdays,
        month_day,
        when_done,
    })
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .unwrap()
        .pred_opt()
        .unwrap()
        .day()
}

fn add_months(d: NaiveDate, n: u32, day: u32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + n as i32;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    NaiveDate::from_ymd_opt(y, m, day.min(days_in_month(y, m))).unwrap()
}

/// The first date the rule falls on at or after `from` (for a new recurring task).
pub fn first_on_or_after(rule: &Rule, from: NaiveDate) -> NaiveDate {
    match rule.unit {
        Unit::Week if !rule.weekdays.is_empty() => {
            let mut d = from;
            for _ in 0..7 {
                if rule.weekdays.contains(&d.weekday()) {
                    return d;
                }
                d = d.succ_opt().unwrap();
            }
            from
        }
        Unit::Month => match rule.month_day {
            Some(md) => {
                let here = md.min(days_in_month(from.year(), from.month()));
                if from.day() <= here {
                    NaiveDate::from_ymd_opt(from.year(), from.month(), here).unwrap()
                } else {
                    add_months(from.with_day(1).unwrap(), 1, md)
                }
            }
            None => from,
        },
        _ => from,
    }
}

/// The next date after `base` (the task's date, or the day it was ticked for `when done`).
pub fn next(rule: &Rule, base: NaiveDate) -> NaiveDate {
    match rule.unit {
        Unit::Day => base + Duration::days(rule.every as i64),
        Unit::Week => {
            if rule.weekdays.is_empty() {
                return base + Duration::weeks(rule.every as i64);
            }
            // Next listed weekday in this week, else the first listed one `every` weeks on.
            let mut d = base.succ_opt().unwrap();
            let week_start = base - Duration::days(base.weekday().num_days_from_monday() as i64);
            for _ in 0..7 {
                if d - week_start >= Duration::days(7) {
                    break;
                }
                if rule.weekdays.contains(&d.weekday()) {
                    return d;
                }
                d = d.succ_opt().unwrap();
            }
            let next_week = week_start + Duration::weeks(rule.every as i64);
            let first = rule
                .weekdays
                .iter()
                .map(|w| w.num_days_from_monday())
                .min()
                .unwrap_or(0);
            next_week + Duration::days(first as i64)
        }
        Unit::Month => add_months(base, rule.every, rule.month_day.unwrap_or(base.day())),
        Unit::Year => add_months(base, 12 * rule.every, base.day()),
    }
}

/// The next due date of a task with `rule` that was due on `due` (or undated) and ticked on `today`.
pub fn next_due(rule_text: &str, due: Option<&str>, today: &str) -> Option<String> {
    let rule = parse(rule_text)?;
    let today_d = date(today)?;
    let base = if rule.when_done {
        today_d
    } else {
        due.and_then(date).unwrap_or(today_d)
    };
    let mut n = next(&rule, base);
    // A long-overdue task jumps to the first date after today, not to another past day.
    let mut guard = 0;
    while n <= today_d && !rule.when_done && guard < 1000 {
        n = next(&rule, n);
        guard += 1;
    }
    // Past year 9999 the date would no longer be read back.
    (n.year() <= 9999).then(|| fmt(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        date(s).unwrap()
    }

    #[test]
    fn parses_and_steps() {
        let r = parse("🔁 every week on Monday").unwrap();
        assert_eq!(r.weekdays, vec![Weekday::Mon]);
        // 2026-12-21 is a Monday.
        assert_eq!(next(&r, d("2026-12-21")), d("2026-12-28"));
        let r = parse("every month on the 1st").unwrap();
        assert_eq!(next(&r, d("2026-12-01")), d("2027-01-01"));
        assert_eq!(first_on_or_after(&r, d("2026-12-20")), d("2027-01-01"));
        let r = parse("every 2 days").unwrap();
        assert_eq!(next(&r, d("2026-12-30")), d("2027-01-01"));
        let r = parse("every weekday").unwrap();
        assert_eq!(next(&r, d("2026-12-25")), d("2026-12-28")); // Fri -> Mon
        let r = parse("every week on Tuesday, Thursday").unwrap();
        assert_eq!(next(&r, d("2026-12-22")), d("2026-12-24"));
        assert_eq!(next(&r, d("2026-12-24")), d("2026-12-29"));
        let r = parse("every month on the 31st").unwrap();
        assert_eq!(next(&r, d("2027-01-31")), d("2027-02-28"));
    }

    #[test]
    fn huge_intervals_and_years_do_not_panic() {
        for unit in ["days", "weeks", "months", "years"] {
            for n in ["4294967295", "3651", "99999999999999"] {
                assert_eq!(
                    next_due(&format!("every {n} {unit}"), None, "2026-12-20"),
                    None
                );
            }
            let _ = next_due(
                &format!("every 3650 {unit}"),
                Some("9999-12-31"),
                "2026-12-20",
            );
        }
        assert_eq!(date("+262142-12-31"), None);
        assert_eq!(
            next_due("every day", Some("+262142-12-31"), "2026-12-20").as_deref(),
            Some("2026-12-21")
        );
    }

    #[test]
    fn overdue_jumps_past_today() {
        assert_eq!(
            next_due("every day", Some("2026-12-10"), "2026-12-20").as_deref(),
            Some("2026-12-21")
        );
        assert_eq!(
            next_due("every day when done", Some("2026-12-10"), "2026-12-20").as_deref(),
            Some("2026-12-21")
        );
    }
}
