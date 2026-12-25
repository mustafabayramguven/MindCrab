//! DayCrab: the parts of the core behind the DayCrab app and its widgets. Smart lists,
//! ticking without waiting on the network, repeating tasks, carrying over yesterday's
//! tasks, the chain, habits and the week's numbers.
//!
//! Nothing here talks to the server: changes go on the device at once and into the
//! queue, and the app sends the queue in the background (`flush_pending`), so a tap in
//! a widget never hangs on a slow or captive-portal network.

use crate::habits::{self, HabitKind, HabitView};
use crate::store::Pending;
use crate::{
    CoreError, EditResult, MindCrab, TaskDraft, TaskItem, TaskRef, append_under, bad, changed,
    check_draft, fold, is_date, nlp, recur, sort_day, tasks,
};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, BTreeSet};

/// Words starting with `#` (not only digits), like Obsidian tags.
pub fn tags_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        if let Some(t) = tag_word(w)
            && !out.iter().any(|o| fold(o) == fold(t))
        {
            out.push(t.to_string());
        }
    }
    out
}

fn tag_word(w: &str) -> Option<&str> {
    let t = w.strip_prefix('#')?;
    let t = t.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
    (!t.is_empty()
        && t.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
        && !t.chars().all(|c| c.is_ascii_digit()))
    .then_some(t)
}

pub fn without_tags(text: &str) -> String {
    let s: Vec<&str> = text
        .split_whitespace()
        .filter(|w| tag_word(w).is_none())
        .collect();
    if s.is_empty() {
        text.to_string()
    } else {
        s.join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SmartList {
    /// Tasks of today, done ones included.
    Today,
    Tomorrow,
    /// Open tasks of the next 7 days, today included.
    Week,
    /// Open tasks dated before today.
    Overdue,
    /// Open tasks after today.
    Upcoming,
    /// Open tasks with no day.
    Someday,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TagCount {
    pub tag: String,
    pub open: u32,
    pub done: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DoneResult {
    pub path: String,
    /// Where the task is now, for the next change.
    pub line: u32,
    pub raw: String,
    pub done: bool,
    /// The day of the next occurrence that was added (repeating tasks).
    pub next_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum CrabMood {
    /// Nothing done yet and no chain to keep.
    Sleepy,
    /// A chain is running and today is still open.
    Waiting,
    /// Something done today.
    Happy,
    /// A milestone today.
    Proud,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ChainView {
    /// Days in a row with at least one task or habit done (frozen days bridge, but do
    /// not add).
    pub streak: u32,
    pub best: u32,
    pub freezes_used: u32,
    pub freezes_left: u32,
    pub today_active: bool,
    /// Set on the day the chain reaches 7, 30, 100 or 365.
    pub milestone: Option<u32>,
    pub next_milestone: Option<u32>,
    pub mood: CrabMood,
    /// The last 14 days, oldest first.
    pub days: Vec<DayCount>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DayCount {
    pub date: String,
    /// Tasks finished that day.
    pub done: u32,
    /// Tasks of that day (dated, or finished that day).
    pub total: u32,
    /// Counts for the chain (a task or a good habit done).
    pub active: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct WeekStats {
    /// The last 7 days, oldest first.
    pub days: Vec<DayCount>,
    pub done_week: u32,
    pub done_prev_week: u32,
    /// Done out of planned in the last 7 days, 0–100.
    pub rate: u32,
    /// Tasks done in each of the last 8 weeks (Monday to Sunday), oldest first.
    pub weeks: Vec<u32>,
    /// Tags of the tasks done in the last 7 days, most first.
    pub tags: Vec<TagCount>,
    /// Habit check-ins kept in the last 7 days, out of those due.
    pub habit_rate: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct HabitDraft {
    pub name: String,
    pub kind: HabitKind,
    /// Daily target of a counted habit (`su 8`); 1 otherwise.
    pub target: u32,
    /// 0 for every day, else times per week.
    pub per_week: u32,
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum HabitOp {
    Plus,
    Minus,
    Done,
    Undo,
    Slip,
    Unslip,
    Set { value: u32 },
}

fn d(s: &str) -> Result<NaiveDate, CoreError> {
    recur::date(s).ok_or_else(|| bad("date must be YYYY-MM-DD"))
}

/// Day → tasks done that day: the `✅` date, else a done task's own day.
fn done_on(t: &TaskItem) -> Option<&str> {
    if !t.done {
        return None;
    }
    t.done_date.as_deref().or(t.date.as_deref())
}

impl MindCrab {
    /// Every task with its subtasks counted (all notes).
    fn all_items(&self) -> Vec<TaskItem> {
        let st = self.state.lock().unwrap();
        st.notes
            .iter()
            .flat_map(|(p, e)| self.task_items(&st, p, e))
            .collect()
    }

    /// Adds a line (or block) to the daily note of `date` under "Tasks", on the device.
    fn put_in_daily(&self, date: &str, block: &str) -> Result<String, CoreError> {
        let mut st = self.state.lock().unwrap();
        let path = format!("{}/{date}.md", st.daily_dir.trim_matches('/'));
        let content = self.store.read_note(&path).ok();
        let new = append_under(content.as_deref(), date, block, "Tasks");
        self.save_local(&mut st, &path, &new)?;
        Ok(path)
    }

    fn queue(&self, op: Pending) -> Result<(), CoreError> {
        let mut st = self.state.lock().unwrap();
        st.pending.push(op);
        self.store.save_state(&st)
    }

    fn habit_log_text(&self) -> String {
        self.store
            .read_note(habits::HABITS_PATH)
            .unwrap_or_default()
    }

    fn habit_append(&self, line: &str) -> Result<(), CoreError> {
        let path = habits::HABITS_PATH.to_string();
        let content = self.store.read_note(&path).ok();
        let new = append_under(content.as_deref(), "Habits", line, habits::LOG_HEADING);
        self.save_local(&mut self.state.lock().unwrap(), &path, &new)?;
        self.queue(Pending::Api {
            endpoint: "/append".into(),
            path: path.clone(),
            body: serde_json::json!({
                "path": path, "text": line, "heading": habits::LOG_HEADING,
            }),
        })
    }

    /// Days that count for the chain: a task finished, or a good habit kept.
    fn active_days(
        &self,
        items: &[TaskItem],
        log: &habits::Log,
        today: NaiveDate,
    ) -> BTreeSet<NaiveDate> {
        let oldest = habits::history_start(today);
        let mut set: BTreeSet<NaiveDate> = items
            .iter()
            .filter_map(done_on)
            .filter_map(recur::date)
            .filter(|x| (oldest..=today).contains(x))
            .collect();
        for def in log.defs.iter().filter(|h| h.kind != HabitKind::Bad) {
            for (_, date) in log.events.keys().filter(|(id, _)| *id == def.id) {
                if let Some(x) = recur::date(date) {
                    let v = habits::view_day(log, def, x);
                    if v.success && (oldest..=today).contains(&x) {
                        set.insert(x);
                    }
                }
            }
        }
        set
    }

    fn day_counts(
        &self,
        items: &[TaskItem],
        active: &BTreeSet<NaiveDate>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<DayCount> {
        let mut out = Vec::new();
        let mut x = from;
        while x <= to {
            let ds = recur::fmt(x);
            let done = items
                .iter()
                .filter(|t| done_on(t) == Some(ds.as_str()))
                .count() as u32;
            let planned = items
                .iter()
                .filter(|t| {
                    t.date.as_deref() == Some(ds.as_str()) && done_on(t) != Some(ds.as_str())
                })
                .count() as u32;
            out.push(DayCount {
                date: ds,
                done,
                total: done + planned,
                active: active.contains(&x),
            });
            x += Duration::days(1);
        }
        out
    }
}

#[uniffi::export]
impl MindCrab {
    /// Reads quick-add text: "yarın 9'da #okul ödev !!" → text, day, time, priority,
    /// repeat and chips. Tokens in `ignore` stay in the text.
    pub fn parse_quick(
        &self,
        input: String,
        today: String,
        ignore: Vec<String>,
    ) -> nlp::QuickParse {
        nlp::parse(&input, &today, &ignore)
    }

    /// A task with its subtasks in one go, in the daily note of `draft.date` (else
    /// `today`) under "Tasks".
    pub fn add_task_tree(
        &self,
        draft: TaskDraft,
        subtasks: Vec<String>,
        today: String,
    ) -> Result<EditResult, CoreError> {
        let _w = self.write_guard();
        let subs: Vec<String> = subtasks
            .iter()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .collect();
        if subs.is_empty() {
            return self.add_task(draft, today);
        }
        let dr = check_draft(&draft)?;
        let date = draft
            .date
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or(today);
        if !is_date(&date) {
            return Err(bad("date must be YYYY-MM-DD"));
        }
        let mut block = tasks::new_line(
            &dr.text,
            draft.date.as_deref().filter(|x| !x.is_empty()),
            dr.start.as_deref(),
            dr.end.as_deref(),
            draft.priority,
        );
        for s in &subs {
            block.push_str("\n    ");
            block.push_str(&tasks::new_line(s, None, None, None, 0));
        }
        let path = self.put_in_daily(&date, &block)?;
        self.queue(Pending::Api {
            endpoint: "/append".into(),
            path: path.clone(),
            body: serde_json::json!({"path": path, "text": block, "heading": "Tasks"}),
        })?;
        Ok(EditResult { path, sent: false })
    }

    /// Marks a task done or open, on the device and in the queue, without waiting on
    /// the network. Finds the task again when its line moved, does nothing when it is
    /// already in that state (a double tap), and adds the next occurrence of a
    /// repeating task. Send the queue afterwards with `flush_pending`.
    pub fn set_done(
        &self,
        task: TaskRef,
        text: String,
        done: bool,
        today: String,
    ) -> Result<DoneResult, CoreError> {
        let _w = self.write_guard();
        let content = self.store.read_note(&task.path)?;
        let (line, raw) =
            tasks::relocate(&content, task.line as usize, &task.raw, &text).ok_or_else(changed)?;
        let cur = tasks::parse(&content)
            .into_iter()
            .find(|t| t.line == line)
            .ok_or_else(changed)?;
        if cur.done == done {
            return Ok(DoneResult {
                path: task.path,
                line: line as u32,
                raw,
                done,
                next_date: None,
            });
        }
        let new = tasks::toggle(&content, line, &raw, &today).ok_or_else(changed)?;
        let new_raw = new
            .split('\n')
            .nth(line - 1)
            .unwrap_or("")
            .trim_end_matches('\r')
            .to_string();
        {
            let mut st = self.state.lock().unwrap();
            self.save_local(&mut st, &task.path, &new)?;
            let raw = crate::checkbox_first(&mut st, &task.path, line as u32, &raw);
            st.pending.push(Pending::Toggle {
                path: task.path.clone(),
                line: line as u32,
                raw,
                today: Some(today.clone()),
            });
            self.store.save_state(&st)?;
        }
        let mut next_date = None;
        if done && let Some(rule) = cur.recur.clone() {
            let item_date = self
                .task_at(task.path.clone(), line as u32)
                .and_then(|t| t.date);
            let base = cur.due.clone().or(cur.scheduled.clone()).or(item_date);
            if let Some(next) = recur::next_due(&rule, base.as_deref(), &today) {
                let dup = {
                    let st = self.state.lock().unwrap();
                    st.notes.values().any(|e| {
                        e.tasks.iter().any(|t| {
                            // Any open copy of the same repeating task counts: with
                            // "when done" the next date moves with the tick day, so a
                            // tick, untick and tick again must not make a second one.
                            !t.done
                                && t.text == cur.text
                                && t.recur.as_deref() == Some(rule.as_str())
                        })
                    })
                };
                if !dup {
                    // A time written inside the text stays there; a leading range moves along.
                    let inline = cur.end.is_none()
                        && cur.time.is_some()
                        && tasks::parse(&format!("- [ ] {}", cur.text))
                            .first()
                            .is_some_and(|t| t.time.is_some() && t.text == cur.text);
                    let (start, end) = if inline {
                        (None, None)
                    } else {
                        (cur.time.clone(), cur.end.clone())
                    };
                    let text = format!("{} 🔁 {rule}", cur.text);
                    let line = tasks::new_line(
                        &text,
                        Some(&next),
                        start.as_deref(),
                        end.as_deref(),
                        cur.priority,
                    );
                    let path = self.put_in_daily(&next, &line)?;
                    self.queue(Pending::Api {
                        endpoint: "/tasks".into(),
                        path,
                        body: serde_json::json!({
                            "text": text, "due": next, "start": start, "end": end,
                            "priority": cur.priority,
                        }),
                    })?;
                    next_date = Some(next);
                }
            }
        }
        Ok(DoneResult {
            path: task.path,
            line: line as u32,
            raw: new_raw,
            done,
            next_date,
        })
    }

    /// One of the smart lists, optionally only tasks with `tag`.
    pub fn smart_list(&self, list: SmartList, today: String, tag: Option<String>) -> Vec<TaskItem> {
        let t0 = recur::date(&today);
        let shift = |n: i64| {
            t0.map(|x| recur::fmt(x + Duration::days(n)))
                .unwrap_or_default()
        };
        let tomorrow = shift(1);
        let week_end = shift(6);
        let want = tag.as_deref().map(|t| fold(t.trim_start_matches('#')));
        let mut v: Vec<TaskItem> = self
            .listed_tasks()
            .into_iter()
            .filter(|t| {
                want.as_ref()
                    .is_none_or(|w| t.tags.iter().any(|x| fold(x) == *w))
            })
            .filter(|t| {
                let dt = t.date.as_deref();
                match list {
                    SmartList::Today => dt == Some(today.as_str()),
                    SmartList::Tomorrow => dt == Some(tomorrow.as_str()),
                    SmartList::Week => {
                        !t.done && dt.is_some_and(|x| x >= today.as_str() && x <= week_end.as_str())
                    }
                    SmartList::Overdue => !t.done && dt.is_some_and(|x| x < today.as_str()),
                    SmartList::Upcoming => !t.done && dt.is_some_and(|x| x > today.as_str()),
                    SmartList::Someday => !t.done && dt.is_none(),
                }
            })
            .collect();
        match list {
            SmartList::Today | SmartList::Tomorrow => sort_day(&mut v),
            _ => v.sort_by(|a, b| {
                a.date
                    .cmp(&b.date)
                    .then_with(|| {
                        a.time
                            .clone()
                            .unwrap_or("99".into())
                            .cmp(&b.time.clone().unwrap_or("99".into()))
                    })
                    .then_with(|| b.priority.cmp(&a.priority))
            }),
        }
        v
    }

    /// Tags in use, by open tasks.
    pub fn tags(&self) -> Vec<TagCount> {
        let mut m: BTreeMap<String, TagCount> = BTreeMap::new();
        for t in self.all_items() {
            for tag in &t.tags {
                let e = m.entry(fold(tag)).or_insert_with(|| TagCount {
                    tag: tag.clone(),
                    open: 0,
                    done: 0,
                });
                if t.done {
                    e.done += 1;
                } else {
                    e.open += 1;
                }
            }
        }
        let mut v: Vec<TagCount> = m.into_values().collect();
        v.sort_by(|a, b| {
            b.open
                .cmp(&a.open)
                .then_with(|| fold(&a.tag).cmp(&fold(&b.tag)))
        });
        v
    }

    /// Moves every open overdue task to `today` (writes `📅 today`). Returns how many.
    pub fn carry_over(&self, today: String) -> Result<u32, CoreError> {
        let _w = self.write_guard();
        d(&today)?;
        let items = self.smart_list(SmartList::Overdue, today.clone(), None);
        let mut n = 0;
        for t in items {
            let Ok(content) = self.store.read_note(&t.path) else {
                continue;
            };
            let Some((line, raw)) = tasks::relocate(&content, t.line as usize, &t.raw, &t.text)
            else {
                continue;
            };
            let e = tasks::Edit {
                due: Some(today.clone()),
                ..Default::default()
            };
            let Some(new) = tasks::edit(&content, line, &raw, &e, &today) else {
                continue;
            };
            self.save_local(&mut self.state.lock().unwrap(), &t.path, &new)?;
            self.queue(Pending::Api {
                endpoint: "/tasks/edit".into(),
                path: t.path.clone(),
                body: serde_json::json!({"path": t.path, "line": line, "raw": raw, "due": today}),
            })?;
            n += 1;
        }
        Ok(n)
    }

    /// The chain: days in a row with something done, 2 forgiven misses a month.
    pub fn chain(&self, today: String) -> Result<ChainView, CoreError> {
        let t = d(&today)?;
        let items = self.all_items();
        let log = habits::parse(&self.habit_log_text());
        let active = self.active_days(&items, &log, t);
        let (streak, used) = habits::chain(&active, t, None);
        let best = habits::best_chain(&active, t).max(streak);
        let today_active = active.contains(&t);
        let milestone = habits::MILESTONES
            .iter()
            .copied()
            .find(|m| *m == streak && today_active);
        let mood = if milestone.is_some() {
            CrabMood::Proud
        } else if today_active {
            CrabMood::Happy
        } else if streak > 0 {
            CrabMood::Waiting
        } else {
            CrabMood::Sleepy
        };
        Ok(ChainView {
            streak,
            best,
            freezes_used: used,
            freezes_left: habits::FREEZES_PER_MONTH.saturating_sub(used),
            today_active,
            milestone,
            next_milestone: habits::MILESTONES.iter().copied().find(|m| *m > streak),
            mood,
            days: self.day_counts(&items, &active, t - Duration::days(13), t),
        })
    }

    /// The week's numbers for the statistics screen.
    pub fn week_stats(&self, today: String) -> Result<WeekStats, CoreError> {
        let t = d(&today)?;
        let items = self.all_items();
        let log = habits::parse(&self.habit_log_text());
        let active = self.active_days(&items, &log, t);
        let days = self.day_counts(&items, &active, t - Duration::days(6), t);
        let prev = self.day_counts(
            &items,
            &active,
            t - Duration::days(13),
            t - Duration::days(7),
        );
        let done_week: u32 = days.iter().map(|x| x.done).sum();
        let total: u32 = days.iter().map(|x| x.total).sum();
        let monday = t - Duration::days(t.weekday().num_days_from_monday() as i64);
        let weeks = (0..8)
            .rev()
            .map(|w| {
                let from = monday - Duration::weeks(w);
                let to = from + Duration::days(6);
                items
                    .iter()
                    .filter_map(done_on)
                    .filter_map(recur::date)
                    .filter(|x| *x >= from && *x <= to)
                    .count() as u32
            })
            .collect();
        let from = recur::fmt(t - Duration::days(6));
        let mut tags: BTreeMap<String, TagCount> = BTreeMap::new();
        for it in items
            .iter()
            .filter(|x| done_on(x).is_some_and(|dd| dd >= from.as_str() && dd <= today.as_str()))
        {
            for tag in &it.tags {
                tags.entry(fold(tag))
                    .or_insert_with(|| TagCount {
                        tag: tag.clone(),
                        open: 0,
                        done: 0,
                    })
                    .done += 1;
            }
        }
        let mut tags: Vec<TagCount> = tags.into_values().collect();
        tags.sort_by_key(|t| std::cmp::Reverse(t.done));
        let (mut kept, mut due) = (0u32, 0u32);
        for def in log.defs.iter().filter(|h| !h.archived && h.per_week == 0) {
            for back in 0..7 {
                let x = t - Duration::days(back);
                if recur::date(&def.since).is_some_and(|s| x < s) {
                    continue;
                }
                due += 1;
                if habits::view_day(&log, def, x).success {
                    kept += 1;
                }
            }
        }
        Ok(WeekStats {
            done_week,
            done_prev_week: prev.iter().map(|x| x.done).sum(),
            rate: (done_week * 100).checked_div(total).unwrap_or(0).min(100),
            days,
            weeks,
            tags,
            habit_rate: (kept * 100).checked_div(due).unwrap_or(0),
        })
    }

    /// Active habits in the order they were made.
    pub fn habits(&self, today: String) -> Vec<HabitView> {
        let Some(t) = recur::date(&today) else {
            return vec![];
        };
        let log = habits::parse(&self.habit_log_text());
        let mut defs: Vec<&habits::HabitDef> = log.defs.iter().filter(|h| !h.archived).collect();
        defs.sort_by_key(|h| h.order);
        defs.into_iter().map(|h| habits::view(&log, h, t)).collect()
    }

    /// Starts a habit; returns its id.
    pub fn add_habit(&self, draft: HabitDraft, today: String) -> Result<String, CoreError> {
        let _w = self.write_guard();
        d(&today)?;
        let name = draft.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(bad("habit name must not be empty"));
        }
        let log = habits::parse(&self.habit_log_text());
        let base = habits::slug(&name);
        let mut id = base.clone();
        let mut n = 2;
        while log.defs.iter().any(|h| h.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        let line = habits::def_line(
            &id,
            &name,
            &draft.kind,
            draft.target,
            draft.per_week,
            &today,
        );
        self.habit_append(&line)?;
        Ok(id)
    }

    /// Changes a habit's name, kind, target or frequency (its history stays).
    pub fn edit_habit(&self, id: String, draft: HabitDraft) -> Result<(), CoreError> {
        let _w = self.write_guard();
        let log = habits::parse(&self.habit_log_text());
        let h = log
            .defs
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| CoreError::NotFound { msg: id.clone() })?;
        let name = draft.name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if name.is_empty() {
            h.name.clone()
        } else {
            name
        };
        let line = habits::def_line(
            &id,
            &name,
            &draft.kind,
            draft.target,
            draft.per_week,
            &h.since,
        );
        self.habit_append(&line)
    }

    /// Hides a habit; its log stays in the note.
    pub fn archive_habit(&self, id: String) -> Result<(), CoreError> {
        let _w = self.write_guard();
        self.habit_append(&format!("- archive {}", id.trim()))
    }

    /// Records a check-in and returns the habit as it is now.
    pub fn log_habit(
        &self,
        id: String,
        date: String,
        op: HabitOp,
        today: String,
    ) -> Result<HabitView, CoreError> {
        let _w = self.write_guard();
        d(&date)?;
        let t = d(&today)?;
        let log = habits::parse(&self.habit_log_text());
        let def = log
            .defs
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| CoreError::NotFound { msg: id.clone() })?;
        let cur = habits::view_day(&log, def, d(&date)?).value;
        let ev = match op {
            HabitOp::Plus => "+1".to_string(),
            HabitOp::Minus if cur == 0 => return Ok(habits::view(&log, def, t)),
            HabitOp::Minus => "-1".to_string(),
            HabitOp::Done => "done".to_string(),
            HabitOp::Undo => "undo".to_string(),
            HabitOp::Slip => "slip".to_string(),
            HabitOp::Unslip if cur == 0 => return Ok(habits::view(&log, def, t)),
            HabitOp::Unslip => "unslip".to_string(),
            HabitOp::Set { value } => format!("={value}"),
        };
        self.habit_append(&format!("- log {date} {id} {ev}"))?;
        let log = habits::parse(&self.habit_log_text());
        let def = log.defs.iter().find(|h| h.id == id).ok_or_else(changed)?;
        Ok(habits::view(&log, def, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TaskDraft;

    fn mc() -> (tempfile::TempDir, std::sync::Arc<MindCrab>) {
        let dir = tempfile::tempdir().unwrap();
        let m = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
        (dir, m)
    }

    fn draft(text: &str, date: Option<&str>, recur: Option<&str>) -> TaskDraft {
        TaskDraft {
            text: text.into(),
            date: date.map(Into::into),
            start: None,
            end: None,
            priority: 0,
            recur: recur.map(Into::into),
        }
    }

    #[test]
    fn tags() {
        assert_eq!(
            tags_of("ödev #okul #Okul #2026 x#y #a/b."),
            vec!["okul", "a/b"]
        );
        assert_eq!(without_tags("ödev #okul bitir"), "ödev bitir");
    }

    #[test]
    fn parallel_ticks_keep_every_tick() {
        let (_d, m) = mc();
        let subs: Vec<String> = (1..=8).map(|i| format!("Adım {i}")).collect();
        m.add_task_tree(draft("Büyük iş", None, None), subs, "2026-12-20".into())
            .unwrap();
        let big = m
            .smart_list(SmartList::Today, "2026-12-20".into(), None)
            .into_iter()
            .find(|t| t.text == "Büyük iş")
            .unwrap();
        let kids = m.subtasks(big.path.clone(), big.line);
        std::thread::scope(|s| {
            for k in &kids {
                let m = m.clone();
                s.spawn(move || {
                    let r = TaskRef {
                        path: k.path.clone(),
                        line: k.line,
                        raw: k.raw.clone(),
                    };
                    m.set_done(r, k.text.clone(), true, "2026-12-20".into())
                        .unwrap();
                });
            }
        });
        let big = m
            .find_task(big.path.clone(), big.text.clone(), big.line)
            .unwrap();
        assert_eq!((big.subtasks_done, big.subtasks_total), (8, 8));
    }

    #[test]
    fn when_done_repeat_is_not_doubled() {
        let (_d, m) = mc();
        m.add_task(
            draft("Spor", Some("2026-12-21"), Some("every week when done")),
            "2026-12-21".into(),
        )
        .unwrap();
        let find = |m: &MindCrab| {
            m.agenda("2026-12-01".into(), "2027-01-31".into(), true)
                .into_iter()
                .filter(|t| t.text == "Spor")
                .collect::<Vec<_>>()
        };
        let t = find(&m)[0].clone();
        let r = |t: &TaskItem| TaskRef {
            path: t.path.clone(),
            line: t.line,
            raw: t.raw.clone(),
        };
        m.set_done(r(&t), t.text.clone(), true, "2026-12-21".into())
            .unwrap();
        let t = find(&m).into_iter().find(|x| x.done).unwrap();
        m.set_done(r(&t), t.text.clone(), false, "2026-12-21".into())
            .unwrap();
        let t = find(&m)
            .into_iter()
            .find(|x| x.date.as_deref() == Some("2026-12-21"))
            .unwrap();
        m.set_done(r(&t), t.text.clone(), true, "2026-12-22".into())
            .unwrap();
        let open = find(&m).into_iter().filter(|x| !x.done).count();
        assert_eq!(open, 1);
    }

    #[test]
    fn double_tap_and_moved_lines() {
        let (_d, m) = mc();
        m.add_task(draft("Süt al", None, None), "2026-12-20".into())
            .unwrap();
        m.add_task(draft("Ekmek", None, None), "2026-12-20".into())
            .unwrap();
        let t = m.smart_list(SmartList::Today, "2026-12-20".into(), None);
        let ekmek = t.iter().find(|x| x.text == "Ekmek").unwrap().clone();
        let r = TaskRef {
            path: ekmek.path.clone(),
            line: ekmek.line,
            raw: ekmek.raw.clone(),
        };
        let a = m
            .set_done(r.clone(), ekmek.text.clone(), true, "2026-12-20".into())
            .unwrap();
        assert!(a.done);
        // The same tap again (stale widget) changes nothing.
        let b = m
            .set_done(r.clone(), ekmek.text.clone(), true, "2026-12-20".into())
            .unwrap();
        assert_eq!(b.raw, a.raw);
        assert_eq!(m.status().pending, 3);
        // A line shifted above: found by text.
        let r2 = TaskRef {
            path: r.path.clone(),
            line: r.line + 5,
            raw: "- [ ] old".into(),
        };
        let c = m
            .set_done(r2, "Ekmek".into(), false, "2026-12-20".into())
            .unwrap();
        assert!(!c.done);
        let ch = m.chain("2026-12-20".into()).unwrap();
        assert!(!ch.today_active);
    }

    #[test]
    fn repeating_task_comes_back() {
        let (_d, m) = mc();
        m.add_task(
            draft("Spor #saglik", Some("2026-12-21"), Some("every week")),
            "2026-12-20".into(),
        )
        .unwrap();
        let t = m.smart_list(SmartList::Tomorrow, "2026-12-20".into(), None);
        assert_eq!(t[0].recur.as_deref(), Some("every week"));
        assert_eq!(t[0].tags, vec!["saglik"]);
        let r = TaskRef {
            path: t[0].path.clone(),
            line: t[0].line,
            raw: t[0].raw.clone(),
        };
        let res = m
            .set_done(r, t[0].text.clone(), true, "2026-12-21".into())
            .unwrap();
        assert_eq!(res.next_date.as_deref(), Some("2026-12-28"));
        let next = m.agenda("2026-12-28".into(), "2026-12-28".into(), false);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].text, "Spor #saglik");
        let ch = m.chain("2026-12-21".into()).unwrap();
        assert!(ch.today_active);
        assert_eq!(ch.streak, 1);
        assert_eq!(ch.mood, CrabMood::Happy);
    }

    #[test]
    fn carry_over_and_tree() {
        let (_d, m) = mc();
        m.add_task_tree(
            draft("Taşınma", Some("2026-12-18"), None),
            vec!["Kutu al".into(), "Nakliye ara".into()],
            "2026-12-18".into(),
        )
        .unwrap();
        let p = m.projects(false);
        assert_eq!(p[0].subtasks_total, 2);
        assert_eq!(
            m.smart_list(SmartList::Overdue, "2026-12-20".into(), None)
                .len(),
            1
        );
        assert_eq!(m.carry_over("2026-12-20".into()).unwrap(), 1);
        assert!(
            m.smart_list(SmartList::Overdue, "2026-12-20".into(), None)
                .is_empty()
        );
        let today = m.smart_list(SmartList::Today, "2026-12-20".into(), None);
        assert_eq!(today[0].subtasks_total, 2);
    }

    #[test]
    fn habits_round_trip() {
        let (_d, m) = mc();
        let id = m
            .add_habit(
                HabitDraft {
                    name: "Su iç".into(),
                    kind: HabitKind::Count,
                    target: 8,
                    per_week: 0,
                },
                "2026-12-20".into(),
            )
            .unwrap();
        assert_eq!(id, "su-ic");
        let v = m
            .log_habit(
                id.clone(),
                "2026-12-20".into(),
                HabitOp::Plus,
                "2026-12-20".into(),
            )
            .unwrap();
        assert_eq!(v.today_value, 1);
        let v = m
            .log_habit(
                id.clone(),
                "2026-12-20".into(),
                HabitOp::Set { value: 8 },
                "2026-12-20".into(),
            )
            .unwrap();
        assert!(v.today_done);
        assert_eq!(v.streak, 1);
        let ch = m.chain("2026-12-20".into()).unwrap();
        assert!(ch.today_active);
        m.archive_habit(id).unwrap();
        assert!(m.habits("2026-12-20".into()).is_empty());
        let w = m.week_stats("2026-12-20".into()).unwrap();
        assert_eq!(w.days.len(), 7);
        assert_eq!(w.weeks.len(), 8);
    }
}
