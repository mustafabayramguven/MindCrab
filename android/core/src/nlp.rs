//! Quick add in plain Turkish (and English): "yarın 9'da #okul ödev !!" becomes the
//! text "ödev #okul", tomorrow's date, 09:00 and high priority. Every part that was
//! understood comes back as a chip; tapping a chip passes its token in `ignore`, and
//! that piece then stays in the text.

use crate::recur::{self, WEEKDAYS_EN};
use chrono::{Datelike, Duration, NaiveDate, Weekday};

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ChipKind {
    Date,
    Time,
    Repeat,
    Priority,
    Tag,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct QuickChip {
    pub kind: ChipKind,
    /// What the chip shows: "Yarın", "09:00–10:30", "Her pazartesi", "#okul".
    pub label: String,
    /// The words it came from, as typed; pass it in `ignore` to keep them as text.
    pub token: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct QuickParse {
    /// The task text with the understood parts removed (tags stay in it).
    pub text: String,
    pub date: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub priority: i32,
    pub tags: Vec<String>,
    /// Obsidian Tasks rule, e.g. "every week on Monday".
    pub recur: Option<String>,
    pub chips: Vec<QuickChip>,
}

/// (start, end, tokens used) of a time.
type Found = ((u32, u32), Option<(u32, u32)>, usize);

struct Tok<'a> {
    orig: &'a str,
    /// Folded (lowercase, Turkish letters to ASCII), apostrophes kept.
    f: String,
    used: bool,
}

fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'ç' | 'Ç' => vec!['c'],
            'ğ' | 'Ğ' => vec!['g'],
            'ı' | 'I' | 'İ' => vec!['i'],
            'ö' | 'Ö' => vec!['o'],
            'ş' | 'Ş' => vec!['s'],
            'ü' | 'Ü' => vec!['u'],
            '’' | '‘' | '`' => vec!['\''],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

const DAYS_TR: [&str; 7] = [
    "pazartesi",
    "sali",
    "carsamba",
    "persembe",
    "cuma",
    "cumartesi",
    "pazar",
];
const DAYS_TR_LABEL: [&str; 7] = [
    "Pazartesi",
    "Salı",
    "Çarşamba",
    "Perşembe",
    "Cuma",
    "Cumartesi",
    "Pazar",
];
const MONTHS_TR: [&str; 12] = [
    "ocak", "subat", "mart", "nisan", "mayis", "haziran", "temmuz", "agustos", "eylul", "ekim",
    "kasim", "aralik",
];
const MONTHS_TR_LABEL: [&str; 12] = [
    "Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara",
];
const MONTHS_EN: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
/// Case and place endings that may follow a day, month or number ("cumaya", "9'da").
const SUFFIXES: [&str; 22] = [
    "", "'", "a", "e", "ya", "ye", "da", "de", "ta", "te", "dan", "den", "tan", "ten", "ki",
    "gunu", "'da", "'de", "'ta", "'te", "'a", "'e",
];

fn strip_suffix_any<'a>(word: &'a str, base: &str) -> Option<&'a str> {
    let rest = word.strip_prefix(base)?;
    let rest = rest.trim_start_matches('\'');
    let ok = rest.is_empty()
        || [
            "a", "e", "ya", "ye", "da", "de", "ta", "te", "dan", "den", "tan", "ten", "ki", "n",
            "nda", "nde", "na", "ne", "ndan", "nden",
        ]
        .contains(&rest);
    ok.then_some(rest)
}

/// A unit after a number: "1.5 kg", "1-2 saat", "3/4 sayfa".
fn unit_word(w: &str) -> bool {
    [
        "kg", "kilo", "gr", "gram", "g", "lt", "litre", "ml", "km", "m", "cm", "metre", "saat",
        "sa", "dk", "dakika", "sn", "saniye", "gun", "hafta", "ay", "yil", "sayfa", "bolum",
        "tane", "adet", "kez", "defa", "set", "tekrar", "porsiyon", "bardak", "tl", "lira", "x",
        "%",
    ]
    .iter()
    .any(|u| w == *u || (w.len() > u.len() + 1 && u.len() > 2 && w.starts_with(u)))
}

/// A meal or prayer after "akşam", "sabah": "akşam yemeği", "sabah kahvaltısı".
fn meal_word(w: &str) -> bool {
    [
        "yemek", "yemeg", "kahvalt", "namaz", "ezan", "cay", "kahve", "sporu", "yuruyusu", "haber",
    ]
    .iter()
    .any(|m| w.starts_with(m))
}

/// "pazar" as the market: "pazar alışverişi", "pazara git", "pazar yeri".
fn market(w: &str, next: &str) -> bool {
    next.starts_with("alisveris")
        || next.starts_with("yer")
        || next.starts_with("tezgah")
        || ((w == "pazara" || w == "pazardan")
            && (next.starts_with("git") || next.starts_with("gid") || next.starts_with("ugra")))
}

/// The weekday in a word ("cuma", "cumaya", "pazartesiye", "monday").
fn weekday_word(w: &str) -> Option<usize> {
    // Longest names first: "cumartesi" before "cuma", "pazartesi" before "pazar".
    let mut order: Vec<usize> = (0..7).collect();
    order.sort_by_key(|i| std::cmp::Reverse(DAYS_TR[*i].len()));
    for i in order {
        if strip_suffix_any(w, DAYS_TR[i]).is_some() {
            return Some(i);
        }
    }
    let w = w.trim_end_matches('s');
    WEEKDAYS_EN.iter().position(|e| {
        e.to_ascii_lowercase() == w || (w.len() == 3 && e[..3].eq_ignore_ascii_case(w))
    })
}

fn month_word(w: &str) -> Option<usize> {
    for (i, m) in MONTHS_TR.iter().enumerate() {
        if strip_suffix_any(w, m).is_some() {
            return Some(i);
        }
    }
    MONTHS_EN
        .iter()
        .position(|m| *m == w || (w.len() == 3 && m.starts_with(w)))
}

/// A number with an optional ending: "9", "9'da", "1'i", "15'inde", "3.".
fn number_word(w: &str) -> Option<u32> {
    let digits: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 4 {
        return None;
    }
    let rest = w[digits.len()..].trim_start_matches(['\'', '.']);
    let ok = rest.is_empty()
        || SUFFIXES.contains(&rest)
        || [
            "i", "u", "ı", "inde", "unda", "inci", "uncu", "nci", "st", "nd", "rd", "th", "inden",
            "e", "a", "ye", "ya",
        ]
        .contains(&rest);
    if !ok {
        return None;
    }
    digits.parse().ok()
}

/// "9:30", "09.30", "9:30'da" → (9, 30).
fn clock_word(w: &str) -> Option<(u32, u32)> {
    let digits_end = w
        .find(|c: char| !c.is_ascii_digit() && c != ':' && c != '.')
        .unwrap_or(w.len());
    let core = &w[..digits_end];
    let rest = w[digits_end..].trim_start_matches('\'');
    if !(rest.is_empty() || SUFFIXES.contains(&rest) || ["am", "pm"].contains(&rest)) {
        return None;
    }
    let (h, m) = core.split_once([':', '.'])?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = if rest == "pm" && h < 12 { h + 12 } else { h };
    (h < 24 && m < 60).then_some((h, m))
}

/// "9'da", "15'te", "9am", "7pm": an hour said alone.
fn hour_word(w: &str) -> Option<u32> {
    if let Some(n) = w.strip_suffix("pm").and_then(|x| x.parse::<u32>().ok()) {
        return (n <= 12).then_some(if n == 12 { 12 } else { n + 12 });
    }
    if let Some(n) = w.strip_suffix("am").and_then(|x| x.parse::<u32>().ok()) {
        return (n <= 12).then_some(if n == 12 { 0 } else { n });
    }
    let digits: String = w.chars().take_while(|c| c.is_ascii_digit()).collect();
    let rest = &w[digits.len()..];
    if digits.is_empty() || digits.len() > 2 {
        return None;
    }
    let rest = rest.strip_prefix('\'')?;
    if ![
        "da", "de", "ta", "te", "a", "e", "ya", "ye", "dan", "den", "tan", "ten",
    ]
    .contains(&rest)
    {
        return None;
    }
    digits.parse().ok().filter(|h: &u32| *h < 24)
}

fn hm(h: u32, m: u32) -> String {
    format!("{h:02}:{m:02}")
}

fn day_label(d: NaiveDate, today: NaiveDate) -> String {
    let diff = (d - today).num_days();
    match diff {
        0 => "Bugün".into(),
        1 => "Yarın".into(),
        2..=6 => DAYS_TR_LABEL[d.weekday().num_days_from_monday() as usize].into(),
        _ => format!(
            "{} {} {}",
            d.day(),
            MONTHS_TR_LABEL[d.month0() as usize],
            &DAYS_TR_LABEL[d.weekday().num_days_from_monday() as usize][..3]
        ),
    }
}

fn next_weekday(today: NaiveDate, wd: usize, allow_today: bool) -> NaiveDate {
    let cur = today.weekday().num_days_from_monday() as i64;
    let mut diff = (wd as i64 - cur).rem_euclid(7);
    if diff == 0 && !allow_today {
        diff = 7;
    }
    today + Duration::days(diff)
}

fn repeat_label(rule: &str) -> String {
    let Some(r) = recur::parse(rule) else {
        return rule.to_string();
    };
    use recur::Unit;
    let every = r.every;
    match r.unit {
        Unit::Day if every == 1 => "Her gün".into(),
        Unit::Day => format!("{every} günde bir"),
        Unit::Week if r.weekdays.len() == 5 && !r.weekdays.contains(&Weekday::Sat) => {
            "Hafta içi her gün".into()
        }
        Unit::Week if !r.weekdays.is_empty() => {
            let names: Vec<String> = r
                .weekdays
                .iter()
                .map(|w| DAYS_TR_LABEL[w.num_days_from_monday() as usize].to_lowercase())
                .collect();
            if every == 1 {
                format!("Her {}", names.join(", "))
            } else {
                format!("{every} haftada bir {}", names.join(", "))
            }
        }
        Unit::Week if every == 1 => "Her hafta".into(),
        Unit::Week => format!("{every} haftada bir"),
        Unit::Month => match r.month_day {
            Some(d) => format!("Her ayın {d}'i"),
            None if every == 1 => "Her ay".into(),
            None => format!("{every} ayda bir"),
        },
        Unit::Year => "Her yıl".into(),
    }
}

/// Parses a quick-add line. `today` is `YYYY-MM-DD`; tokens in `ignore` stay text.
pub fn parse(input: &str, today: &str, ignore: &[String]) -> QuickParse {
    let today_d =
        recur::date(today).unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let mut toks: Vec<Tok> = input
        .split_whitespace()
        .map(|w| Tok {
            orig: w,
            f: fold(w).trim_end_matches([',', ';']).to_string(),
            used: false,
        })
        .collect();
    let n = toks.len();
    let mut chips: Vec<QuickChip> = Vec::new();
    let mut date: Option<NaiveDate> = None;
    let mut start: Option<(u32, u32)> = None;
    let mut end: Option<(u32, u32)> = None;
    let mut priority = 0;
    let mut recur_rule: Option<String> = None;
    let mut tags: Vec<String> = Vec::new();

    let span = |toks: &[Tok], a: usize, b: usize| -> String {
        toks[a..b]
            .iter()
            .map(|t| t.orig)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ignored = |toks: &[Tok], a: usize, b: usize| -> bool {
        let s = span(toks, a, b);
        ignore.iter().any(|x| x == &s) || toks[a..b].iter().any(|t| t.used)
    };
    let f =
        |toks: &[Tok], i: usize| -> String { toks.get(i).map(|t| t.f.clone()).unwrap_or_default() };
    fn take(toks: &mut [Tok], a: usize, b: usize) {
        for t in &mut toks[a..b] {
            t.used = true;
        }
    }

    // 1. Repeats: "her gün", "her pazartesi", "her ayın 1'i", "her 2 günde bir", "every …".
    let mut i = 0;
    while i < n {
        let w = f(&toks, i);
        if w == "her" && recur_rule.is_none() {
            let w1 = f(&toks, i + 1);
            let w2 = f(&toks, i + 2);
            let mut found: Option<(String, usize)> = None;
            if w1.starts_with("gun") {
                found = Some(("every day".into(), 2));
            } else if w1 == "hafta" && (w2 == "ici" || w2.starts_with("ici")) {
                found = Some(("every weekday".into(), 3));
            } else if w1.starts_with("hafta") {
                found = Some(("every week".into(), 2));
            } else if w1 == "ayin" {
                if let Some(d) = number_word(&w2).filter(|d| (1..=31).contains(d)) {
                    let suf = match d {
                        1 | 21 | 31 => "st",
                        2 | 22 => "nd",
                        3 | 23 => "rd",
                        _ => "th",
                    };
                    found = Some((format!("every month on the {d}{suf}"), 3));
                }
            } else if w1.starts_with("ay") && w1.len() <= 3 {
                found = Some(("every month".into(), 2));
            } else if w1.starts_with("yil") || w1.starts_with("sene") {
                found = Some(("every year".into(), 2));
            } else if let Some(wd) = weekday_word(&w1) {
                let mut days = vec![wd];
                let mut len = 2;
                while f(&toks, i + len) == "ve" || f(&toks, i + len) == "," {
                    match weekday_word(&f(&toks, i + len + 1)) {
                        Some(x) => {
                            days.push(x);
                            len += 2;
                        }
                        None => break,
                    }
                }
                while let Some(x) = weekday_word(&f(&toks, i + len)) {
                    days.push(x);
                    len += 1;
                }
                let names: Vec<&str> = days.iter().map(|d| WEEKDAYS_EN[*d]).collect();
                found = Some((format!("every week on {}", names.join(", ")), len));
            } else if let Some(k) = number_word(&w1) {
                let unit = if w2.starts_with("gun") {
                    Some("days")
                } else if w2.starts_with("hafta") {
                    Some("weeks")
                } else if w2.starts_with("ay") {
                    Some("months")
                } else {
                    None
                };
                if let Some(u) = unit {
                    let len = if f(&toks, i + 3) == "bir" { 4 } else { 3 };
                    found = Some((format!("every {k} {u}"), len));
                }
            }
            if let Some((rule, len)) = found {
                let len = len.min(n - i);
                if !ignored(&toks, i, i + len) {
                    chips.push(QuickChip {
                        kind: ChipKind::Repeat,
                        label: repeat_label(&rule),
                        token: span(&toks, i, i + len),
                    });
                    take(&mut toks, i, i + len);
                    recur_rule = Some(rule);
                    i += len;
                    continue;
                }
            }
        }
        if (w == "hafta"
            && f(&toks, i + 1) == "ici"
            && f(&toks, i + 2) == "her"
            && f(&toks, i + 3).starts_with("gun"))
            && recur_rule.is_none()
            && !ignored(&toks, i, i + 4)
        {
            chips.push(QuickChip {
                kind: ChipKind::Repeat,
                label: "Hafta içi her gün".into(),
                token: span(&toks, i, i + 4),
            });
            take(&mut toks, i, i + 4);
            recur_rule = Some("every weekday".into());
            i += 4;
            continue;
        }
        if w == "every" && recur_rule.is_none() {
            let mut j = i + 1;
            while j < n {
                let x = f(&toks, j);
                let x = x.trim_end_matches(',');
                let rule_word = x.parse::<u32>().is_ok()
                    || [
                        "day", "days", "week", "weeks", "month", "months", "year", "years",
                        "weekday", "on", "the", "and", "last",
                    ]
                    .contains(&x)
                    || weekday_word(x).is_some()
                    || (x.len() <= 4 && x.chars().next().is_some_and(|c| c.is_ascii_digit()));
                if !rule_word {
                    break;
                }
                j += 1;
            }
            let rule = span(&toks, i, j).to_ascii_lowercase();
            if j > i + 1 && recur::parse(&rule).is_some() && !ignored(&toks, i, j) {
                chips.push(QuickChip {
                    kind: ChipKind::Repeat,
                    label: repeat_label(&rule),
                    token: span(&toks, i, j),
                });
                take(&mut toks, i, j);
                recur_rule = Some(rule);
                i = j;
                continue;
            }
        }
        i += 1;
    }

    // 2. Dates.
    let mut i = 0;
    while i < n && date.is_none() {
        if toks[i].used {
            i += 1;
            continue;
        }
        let w = f(&toks, i);
        let w1 = f(&toks, i + 1);
        let w2 = f(&toks, i + 2);
        let mut found: Option<(NaiveDate, usize)> = None;
        if strip_suffix_any(&w, "bugun").is_some() || w == "today" || w == "tonight" {
            found = Some((today_d, 1));
        } else if w == "bu"
            && ["aksam", "sabah", "gece", "ogle", "oglen", "aksama"].contains(&w1.as_str())
        {
            // "bu akşam": the time word is read below.
            found = Some((today_d, 1));
        } else if strip_suffix_any(&w, "yarin").is_some() || w == "tomorrow" {
            found = Some((today_d + Duration::days(1), 1));
        } else if (w == "obur" || w == "ertesi" || w == "obürgun") && w1.starts_with("gun") {
            found = Some((today_d + Duration::days(2), 2));
        } else if w.starts_with("obur") && w.contains("gun") {
            found = Some((today_d + Duration::days(2), 1));
        } else if w == "haftaya" || (w == "next" && w1 == "week") {
            if let Some(wd) = weekday_word(&w1).filter(|_| w == "haftaya") {
                let monday =
                    today_d - Duration::days(today_d.weekday().num_days_from_monday() as i64);
                found = Some((monday + Duration::days(7 + wd as i64), 2));
            } else if w == "next" {
                found = Some((next_weekday(today_d, 0, false), 2));
            } else {
                found = Some((today_d + Duration::days(7), 1));
            }
        } else if (w == "gelecek" || w == "onumuzdeki") && w1.starts_with("hafta") {
            if let Some(wd) = weekday_word(&w2) {
                let monday =
                    today_d - Duration::days(today_d.weekday().num_days_from_monday() as i64);
                found = Some((monday + Duration::days(7 + wd as i64), 3));
            } else {
                found = Some((next_weekday(today_d, 0, false), 2));
            }
        } else if w == "hafta" && (w1 == "sonu" || w1.starts_with("sonu")) {
            let wd = today_d.weekday().num_days_from_monday();
            let d = if wd >= 5 {
                today_d
            } else {
                next_weekday(today_d, 5, true)
            };
            found = Some((d, 2));
        } else if w == "ay" && w1.starts_with("sonu") {
            let next_month = if today_d.month() == 12 {
                NaiveDate::from_ymd_opt(today_d.year() + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(today_d.year(), today_d.month() + 1, 1)
            }
            .unwrap();
            found = Some((next_month.pred_opt().unwrap(), 2));
        } else if w == "in"
            && number_word(&w1).is_some()
            && (w2.starts_with("day") || w2.starts_with("week"))
        {
            let k = number_word(&w1).unwrap() as i64;
            let days = if w2.starts_with("week") { k * 7 } else { k };
            found = Some((today_d + Duration::days(days), 3));
        } else if let Some(k) = number_word(&w)
            .filter(|_| w1.starts_with("gun") || w1.starts_with("hafta") || w1.starts_with("ay"))
            .filter(|_| w2 == "sonra" || w2.starts_with("icinde") || w1.ends_with("sonra"))
        {
            let k = k as i64;
            let d = if w1.starts_with("gun") {
                today_d + Duration::days(k)
            } else if w1.starts_with("hafta") {
                today_d + Duration::weeks(k)
            } else {
                let total = today_d.year() * 12 + today_d.month0() as i32 + k as i32;
                let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
                NaiveDate::from_ymd_opt(y, m, today_d.day().min(28)).unwrap()
            };
            found = Some((d, 3));
        } else if let Some(wd) = weekday_word(&w).filter(|wd| !(*wd == 6 && market(&w, &w1))) {
            // "cuma", "cumaya", "cuma günü", "friday"
            let len = if w1.starts_with("gunu") { 2 } else { 1 };
            found = Some((next_weekday(today_d, wd, true), len));
        } else if let Some(day) = number_word(&w).filter(|d| (1..=31).contains(d)) {
            // "25 aralık [2027]"
            if let Some(m) = month_word(&w1) {
                let (year, len) = match number_word(&w2).filter(|y| *y >= 2000) {
                    Some(y) => (y as i32, 3),
                    None => (today_d.year(), 2),
                };
                if let Some(mut d) = NaiveDate::from_ymd_opt(year, m as u32 + 1, day) {
                    if len == 2 && d < today_d {
                        d = NaiveDate::from_ymd_opt(year + 1, m as u32 + 1, day).unwrap_or(d);
                    }
                    found = Some((d, len));
                }
            }
        }
        if found.is_none() {
            // "25.12", "25/12", "25.12.2027", "2026-12-25"
            let core: &str = w.split('\'').next().unwrap_or("");
            if let Some(d) = recur::date(core) {
                found = Some((d, 1));
            } else {
                let parts: Vec<&str> = core.split(['.', '/']).collect();
                // "1.5 kg", "3/4 bitti", "1/2": amounts and fractions, not dates.
                let amount = (core.contains('/')
                    && parts.len() == 2
                    && parts[0].len() == 1
                    && parts[1].len() == 1)
                    || unit_word(&w1);
                if !amount
                    && (parts.len() == 2 || parts.len() == 3)
                    && parts
                        .iter()
                        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                {
                    let day: u32 = parts[0].parse().unwrap_or(0);
                    let mon: u32 = parts[1].parse().unwrap_or(0);
                    // "9.30" is a time, not 9 March of the 30th month; months stop at 12.
                    if (1..=31).contains(&day) && (1..=12).contains(&mon) && parts[1].len() <= 2 {
                        let year = parts
                            .get(2)
                            .and_then(|y| y.parse::<i32>().ok())
                            .map(|y| if y < 100 { 2000 + y } else { y })
                            .unwrap_or(today_d.year());
                        if let Some(mut d) = NaiveDate::from_ymd_opt(year, mon, day) {
                            if parts.len() == 2 && d < today_d {
                                d = NaiveDate::from_ymd_opt(year + 1, mon, day).unwrap_or(d);
                            }
                            // A bare "18.30" is more likely a time; dates need a day ≥ 1 and month ≤ 12,
                            // and a two-part value with minutes ≥ 13 never reaches here.
                            found = Some((d, 1));
                        }
                    }
                }
            }
        }
        if let Some((d, len)) = found {
            let len = len.min(n - i);
            if !ignored(&toks, i, i + len) {
                chips.push(QuickChip {
                    kind: ChipKind::Date,
                    label: day_label(d, today_d),
                    token: span(&toks, i, i + len),
                });
                take(&mut toks, i, i + len);
                date = Some(d);
                i += len;
                continue;
            }
        }
        i += 1;
    }

    // 3. Times: "9'da", "saat 9", "akşam 7", "14:00-15:30", "9'dan 11'e", "7pm".
    let mut i = 0;
    while i < n && start.is_none() {
        if toks[i].used && !(f(&toks, i) == "bu") {
            // "bu" of "bu akşam" was taken with the date; the time word after it is free.
        }
        if toks[i].used {
            i += 1;
            continue;
        }
        let w = f(&toks, i);
        let w1 = f(&toks, i + 1);
        let mut found: Option<Found> = None;
        let shift = |h: u32, part: &str| -> u32 {
            match part {
                "aksam" | "aksama" | "ogleden" | "oglen" | "ogle" if h < 12 => h + 12,
                "gece" if (7..12).contains(&h) => h + 12,
                _ => h,
            }
        };
        let part_word = [
            "sabah", "aksam", "aksama", "gece", "oglen", "ogle", "ogleden",
        ]
        .contains(&w.as_str());
        if part_word {
            // "akşam 7", "öğleden sonra 3", "akşam" (19:00 after a day word)
            let (off, num) = if w == "ogleden" && w1 == "sonra" {
                (2, f(&toks, i + 2))
            } else {
                (1, w1.clone())
            };
            if let Some((h, m)) = clock_word(&num) {
                found = Some(((shift(h, &w), m), None, off + 1));
            } else if let Some(h) =
                hour_word(&num).or_else(|| number_word(&num).filter(|h| *h < 24))
            {
                found = Some(((shift(h, &w), 0), None, off + 1));
            } else if i > 0 && toks[i - 1].used && !meal_word(&w1) {
                // "yarın akşam", "bu akşam": a default hour for the part of the day
                // (not in "yarın akşam yemeği", where the words name the meal).
                let h = match w.as_str() {
                    "sabah" => 9,
                    "oglen" | "ogle" => 12,
                    "ogleden" => 15,
                    "gece" => 22,
                    _ => 19,
                };
                found = Some((
                    (h, 0),
                    None,
                    if w == "ogleden" && w1 == "sonra" {
                        2
                    } else {
                        1
                    },
                ));
            }
        } else if w == "saat" || w == "at" {
            // "saat 3 te": a suffix typed apart goes with the number.
            let w2 = f(&toks, i + 2);
            let len = if ["da", "de", "ta", "te"].contains(&w2.as_str()) {
                3
            } else {
                2
            };
            if let Some((h, m)) = clock_word(&w1) {
                found = Some(((h, m), None, len));
            } else if let Some(h) = hour_word(&w1).or_else(|| number_word(&w1).filter(|h| *h < 24))
            {
                let h = if (1..=6).contains(&h) { h + 12 } else { h };
                found = Some(((h, 0), None, len));
            }
        } else if let Some((a, b)) = w
            .split_once('-')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        {
            // "14:00-15:30", "9-11"
            let pa =
                clock_word(a).or_else(|| a.parse::<u32>().ok().filter(|h| *h < 24).map(|h| (h, 0)));
            let pb = clock_word(b).or_else(|| {
                let d: String = b.chars().take_while(|c| c.is_ascii_digit()).collect();
                d.parse::<u32>().ok().filter(|h| *h < 24).map(|h| (h, 0))
            });
            if let (Some(x), Some(y)) = (pa, pb)
                && !unit_word(&w1)
                && (a.contains(':') || a.contains('.') || b.contains('\'') || y.0 > x.0)
            {
                found = Some((x, Some(y), 1));
            }
        } else if let Some(x) = clock_word(&w) {
            // "14:00 - 15:30" / "14:00"
            if (w1 == "-" || w1 == "–")
                && let Some(y) = clock_word(&f(&toks, i + 2))
            {
                found = Some((x, Some(y), 3));
            }
            if found.is_none() {
                found = Some((x, None, 1));
            }
        } else if let Some(h) = hour_word(&w) {
            // "9'dan 11'e" / "9'da"
            let from_word = w.ends_with("dan")
                || w.ends_with("den")
                || w.ends_with("tan")
                || w.ends_with("ten");
            let h = if (1..=6).contains(&h) && !w.ends_with("am") {
                h + 12
            } else {
                h
            };
            if from_word && let Some(h2) = hour_word(&w1) {
                let h2 = if (1..=6).contains(&h2) || h2 < h {
                    (h2 + 12).min(23)
                } else {
                    h2
                };
                found = Some(((h, 0), Some((h2, 0)), 2));
            }
            if found.is_none() {
                found = Some(((h, 0), None, 1));
            }
        }
        if let Some((s, e, len)) = found {
            let len = len.min(n - i);
            if !ignored(&toks, i, i + len) {
                let label = match e {
                    Some(e) => format!("{}–{}", hm(s.0, s.1), hm(e.0, e.1)),
                    None => hm(s.0, s.1),
                };
                chips.push(QuickChip {
                    kind: ChipKind::Time,
                    label,
                    token: span(&toks, i, i + len),
                });
                take(&mut toks, i, i + len);
                start = Some(s);
                end = e.filter(|e| *e > s);
                i += len;
                continue;
            }
        }
        i += 1;
    }

    // 4. Priority and tags.
    for i in 0..n {
        if toks[i].used {
            continue;
        }
        let w = f(&toks, i);
        let p = match w.as_str() {
            "!!!" | "p1" | "!1" => 3,
            "!!" | "p2" | "!2" => 2,
            "!" | "p3" | "!3" => 1,
            _ => 0,
        };
        if p != 0 && priority == 0 && !ignored(&toks, i, i + 1) {
            chips.push(QuickChip {
                kind: ChipKind::Priority,
                label: match p {
                    3 => "Öncelik: en yüksek".into(),
                    2 => "Öncelik: yüksek".into(),
                    _ => "Öncelik: orta".into(),
                },
                token: toks[i].orig.to_string(),
            });
            toks[i].used = true;
            priority = p;
            continue;
        }
        let o = toks[i].orig.trim_end_matches([',', '.', ';']);
        if let Some(tag) = o.strip_prefix('#')
            && !tag.is_empty()
            && tag.chars().next().is_some_and(|c| c.is_alphabetic())
            && tag
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '/')
        {
            let tag = tag.to_lowercase();
            if !tags.contains(&tag) {
                chips.push(QuickChip {
                    kind: ChipKind::Tag,
                    label: format!("#{tag}"),
                    token: toks[i].orig.to_string(),
                });
                tags.push(tag);
            }
        }
    }

    let mut words: Vec<&str> = toks
        .iter()
        .filter(|t| !t.used && !t.orig.starts_with('#'))
        .map(|t| t.orig)
        .collect();
    // Tags go to the end of the line, the way people write them in Obsidian.
    let tag_words: Vec<&str> = toks
        .iter()
        .filter(|t| !t.used && t.orig.starts_with('#'))
        .map(|t| t.orig)
        .collect();
    words.extend(tag_words);
    let text = words
        .join(" ")
        .trim_matches(|c: char| c == ',' || c == '-' || c.is_whitespace())
        .to_string();

    if date.is_none()
        && let Some(r) = recur_rule.as_deref().and_then(recur::parse)
    {
        date = Some(recur::first_on_or_after(&r, today_d));
    }

    QuickParse {
        text,
        date: date.map(recur::fmt),
        start: start.map(|(h, m)| hm(h, m)),
        end: end.map(|(h, m)| hm(h, m)),
        priority,
        tags,
        recur: recur_rule,
        chips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-20 is a Sunday.
    const T: &str = "2026-12-20";

    fn p(s: &str) -> QuickParse {
        parse(s, T, &[])
    }

    #[test]
    fn turkish_days_and_times() {
        let q = p("yarın 9'da #okul ödev teslim");
        assert_eq!(q.date.as_deref(), Some("2026-12-21"));
        assert_eq!(q.start.as_deref(), Some("09:00"));
        assert_eq!(q.text, "ödev teslim #okul");
        assert_eq!(q.tags, vec!["okul"]);

        let q = p("Annemi ara cuma akşam 7");
        assert_eq!(q.date.as_deref(), Some("2026-12-25"));
        assert_eq!(q.start.as_deref(), Some("19:00"));
        assert_eq!(q.text, "Annemi ara");

        let q = p("toplantı pazartesiye 14:00-15:30 !!");
        assert_eq!(q.date.as_deref(), Some("2026-12-21"));
        assert_eq!(q.start.as_deref(), Some("14:00"));
        assert_eq!(q.end.as_deref(), Some("15:30"));
        assert_eq!(q.priority, 2);
        assert_eq!(q.text, "toplantı");

        let q = p("3 gün sonra diş hekimi saat 10");
        assert_eq!(q.date.as_deref(), Some("2026-12-23"));
        assert_eq!(q.start.as_deref(), Some("10:00"));
        assert_eq!(q.text, "diş hekimi");

        let q = p("25 aralık hediye al");
        assert_eq!(q.date.as_deref(), Some("2026-12-25"));
        let q = p("vize 5.1 sınav");
        assert_eq!(q.date.as_deref(), Some("2027-01-05"));
        let q = p("bu akşam koşu");
        assert_eq!(q.date.as_deref(), Some(T));
        assert_eq!(q.start.as_deref(), Some("19:00"));
        assert_eq!(q.text, "koşu");
        let q = p("ders 9'dan 11'e");
        assert_eq!(q.start.as_deref(), Some("09:00"));
        assert_eq!(q.end.as_deref(), Some("11:00"));
    }

    #[test]
    fn plain_words_stay_text() {
        for (input, text) in [
            ("yarın akşam yemeği", "akşam yemeği"),
            ("1.5 kg et al", "1.5 kg et al"),
            ("3/4 bitti", "3/4 bitti"),
            ("1-2 saat çalış", "1-2 saat çalış"),
            ("pazar alışverişi", "pazar alışverişi"),
            ("pazara git", "pazara git"),
        ] {
            let q = p(input);
            assert!(q.text.ends_with(text), "{input}: {q:?}");
            assert!(q.start.is_none(), "{input}: {q:?}");
        }
        assert!(p("1.5 kg et al").date.is_none());
        assert!(p("3/4 bitti").date.is_none());
        assert!(p("pazar alışverişi").date.is_none());
        let q = p("saat 3 te ara");
        assert_eq!(
            (q.start.as_deref(), q.text.as_str()),
            (Some("15:00"), "ara")
        );
        // The real ones still work.
        assert_eq!(p("yarın akşam koşu").start.as_deref(), Some("19:00"));
        assert!(p("pazar spor").date.is_some());
        assert!(p("25/12 doğum günü").date.is_some());
        assert_eq!(p("9-11 ders").end.as_deref(), Some("11:00"));
    }

    #[test]
    fn repeats() {
        let q = p("her pazartesi spor");
        assert_eq!(q.recur.as_deref(), Some("every week on Monday"));
        assert_eq!(q.date.as_deref(), Some("2026-12-21"));
        assert_eq!(q.text, "spor");
        let q = p("kira öde her ayın 1'i");
        assert_eq!(q.recur.as_deref(), Some("every month on the 1st"));
        assert_eq!(q.date.as_deref(), Some("2027-01-01"));
        let q = p("su iç her gün");
        assert_eq!(q.recur.as_deref(), Some("every day"));
        assert_eq!(q.date.as_deref(), Some(T));
        let q = p("her 2 günde bir çiçek sula");
        assert_eq!(q.recur.as_deref(), Some("every 2 days"));
        assert_eq!(q.text, "çiçek sula");
        let q = p("water plants every week on monday");
        assert_eq!(q.recur.as_deref(), Some("every week on monday"));
        assert_eq!(q.text, "water plants");
    }

    #[test]
    fn ignore_keeps_text() {
        let q = parse("cuma kahvaltısı", T, &["cuma".to_string()]);
        assert_eq!(q.date, None);
        assert_eq!(q.text, "cuma kahvaltısı");
    }

    #[test]
    fn english() {
        let q = p("call mom tomorrow at 7pm");
        assert_eq!(q.date.as_deref(), Some("2026-12-21"));
        assert_eq!(q.start.as_deref(), Some("19:00"));
        assert_eq!(q.text, "call mom");
    }
}
