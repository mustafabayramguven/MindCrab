use anyhow::Result;
use crab_core::index::{Index, IndexHook, Prepared};
use crab_core::{AResult, App, AppError, Vault, WriteResult};
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;

/// Indexes Markdown checkboxes into DayCrab's `tasks` table atomically.
pub struct DayHook;

impl IndexHook for DayHook {
    fn migrate(&self, conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tasks(
                path TEXT NOT NULL REFERENCES notes(path) ON DELETE CASCADE,
                line INTEGER NOT NULL,
                text TEXT NOT NULL,
                raw TEXT NOT NULL,
                done INTEGER NOT NULL,
                due TEXT,
                scheduled TEXT,
                done_date TEXT,
                priority INTEGER NOT NULL,
                start_time TEXT,
                end_time TEXT,
                parent INTEGER
            );
            CREATE INDEX IF NOT EXISTS tasks_path ON tasks(path);
            CREATE INDEX IF NOT EXISTS tasks_due ON tasks(done, due, scheduled);",
        )?;
        Ok(())
    }

    fn on_upsert(&self, tx: &Transaction<'_>, p: &Prepared) -> Result<()> {
        tx.execute("DELETE FROM tasks WHERE path=?1", [&p.path])?;
        let parsed = crab_tasks::parse(&p.content);
        let mut ins = tx.prepare_cached(
            "INSERT INTO tasks(path,line,text,raw,done,due,scheduled,done_date,priority,start_time,end_time,parent)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        )?;
        for t in &parsed {
            ins.execute(params![
                p.path,
                t.line as i64,
                t.text,
                t.raw,
                t.done,
                t.due,
                t.scheduled,
                t.done_date,
                t.priority,
                t.time,
                t.end,
                t.parent.map(|x| x as i64)
            ])?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskRow {
    pub path: String,
    pub title: String,
    pub line: i64,
    pub text: String,
    pub raw: String,
    pub done: bool,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub done_date: Option<String>,
    pub priority: i64,
    pub private: bool,
    pub time: Option<String>,
    pub end: Option<String>,
    pub parent: Option<i64>,
    pub date: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct TaskFilter {
    pub include_done: bool,
    pub due_before: Option<String>,
    pub query: Option<String>,
    pub path: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct NewTask {
    pub text: String,
    pub due: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub priority: i32,
    pub path: Option<String>,
    pub parent: Option<(String, usize, String)>,
}

fn bad_req(m: &str) -> AppError {
    AppError::BadRequest(m.into())
}

fn changed_meanwhile() -> AppError {
    AppError::Conflict("the task changed meanwhile — reload and try again".into())
}

fn not_found(p: &str) -> AppError {
    AppError::NotFound(format!("note not found: {p}"))
}

/// The day to stamp on a task: the client's own `YYYY-MM-DD` when it sends one, else
/// the server's local day (`TZ` decides it, e.g. `TZ=Europe/Istanbul` in compose).
fn client_day(today: Option<&str>) -> AResult<String> {
    match today.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            check_date(Some(d), "today", false)?;
            Ok(d.to_string())
        }
        None => Ok(chrono::Local::now().format("%Y-%m-%d").to_string()),
    }
}

fn check_date(d: Option<&str>, what: &str, empty_ok: bool) -> AResult<()> {
    match d {
        None => Ok(()),
        Some("") if empty_ok => Ok(()),
        Some(d) => {
            if d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok() {
                Ok(())
            } else {
                Err(bad_req(&format!("{what} must be YYYY-MM-DD")))
            }
        }
    }
}

fn check_time(t: Option<&str>, what: &str, empty_ok: bool) -> AResult<()> {
    match t {
        None => Ok(()),
        Some("") if empty_ok => Ok(()),
        Some(t) => {
            let b = t.as_bytes();
            let ok = b.len() == 5
                && b[2] == b':'
                && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit())
                && t[..2].parse::<u32>().is_ok_and(|h| h < 24)
                && t[3..].parse::<u32>().is_ok_and(|m| m < 60);
            if ok {
                Ok(())
            } else {
                Err(bad_req(&format!("{what} must be HH:MM (00:00-23:59)")))
            }
        }
    }
}

pub fn query_rows(idx: &Index, include_done: bool) -> Result<Vec<TaskRow>> {
    let mut st = idx.conn.prepare(
        "SELECT t.path, n.title, t.line, t.text, t.raw, t.done, t.due, t.scheduled, t.done_date, t.priority, n.private,
                t.start_time, t.end_time, t.parent
         FROM tasks t JOIN notes n ON n.path = t.path
         WHERE (?1 = 1 OR t.done = 0)
         ORDER BY t.done, COALESCE(t.due, t.scheduled, '9999'), t.priority DESC, t.path, t.line",
    )?;
    Ok(st
        .query_map([include_done as i64], |r| {
            Ok(TaskRow {
                path: r.get(0)?,
                title: r.get(1)?,
                line: r.get(2)?,
                text: r.get(3)?,
                raw: r.get(4)?,
                done: r.get(5)?,
                due: r.get(6)?,
                scheduled: r.get(7)?,
                done_date: r.get(8)?,
                priority: r.get(9)?,
                private: r.get(10)?,
                time: r.get(11)?,
                end: r.get(12)?,
                parent: r.get(13)?,
                date: None,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn fill_dates(rows: &mut [TaskRow], daily_dir: &str) {
    use std::collections::HashMap;
    let at: HashMap<(String, i64), usize> = rows
        .iter()
        .enumerate()
        .map(|(i, t)| ((t.path.clone(), t.line), i))
        .collect();
    let prefix = format!("{}/", daily_dir.trim_matches('/'));
    let daily = |path: &str| {
        let d = path.strip_prefix(&prefix)?.strip_suffix(".md")?;
        (d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok())
            .then(|| d.to_string())
    };
    let dates: Vec<Option<String>> = (0..rows.len())
        .map(|i| {
            let mut cur = i;
            for _ in 0..64 {
                let t = &rows[cur];
                if let Some(d) = t.due.as_ref().or(t.scheduled.as_ref()) {
                    return Some(d.clone());
                }
                match t.parent.and_then(|p| at.get(&(t.path.clone(), p))) {
                    Some(&p) => cur = p,
                    None => break,
                }
            }
            daily(&rows[i].path)
        })
        .collect();
    for (t, d) in rows.iter_mut().zip(dates) {
        t.date = d;
    }
}

pub fn list_tasks(app: &App, f: &TaskFilter) -> AResult<Vec<TaskRow>> {
    let q = f.query.as_deref().map(str::to_lowercase);
    let mut rows = query_rows(&app.idx(), true)?;
    fill_dates(&mut rows, &app.settings.daily_dir);
    Ok(rows
        .into_iter()
        .filter(|t| f.include_done || !t.done)
        .filter(|t| {
            (f.from.is_none() && f.to.is_none())
                || t.date.as_deref().is_some_and(|d| {
                    f.from.as_deref().is_none_or(|a| d >= a)
                        && f.to.as_deref().is_none_or(|b| d <= b)
                })
        })
        .filter(|t| {
            f.path.as_deref().is_none_or(|p| {
                t.path == p || t.path.starts_with(&format!("{}/", p.trim_matches('/')))
            })
        })
        .filter(
            |t| match (&f.due_before, t.due.as_ref().or(t.scheduled.as_ref())) {
                (Some(b), Some(d)) => d.as_str() <= b.as_str(),
                (Some(_), None) => false,
                _ => true,
            },
        )
        .filter(|t| q.as_ref().is_none_or(|q| t.text.to_lowercase().contains(q)))
        .collect())
}

pub fn toggle_task(
    app: &App,
    path: &str,
    line: usize,
    raw: &str,
    today: Option<&str>,
    source: &str,
) -> AResult<WriteResult> {
    let today = client_day(today)?;
    let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
    if !app.vault.exists(&path) {
        return Err(not_found(&path));
    }
    let content = app.vault.read(&path)?;
    let new = crab_tasks::toggle(&content, line, raw, &today).ok_or_else(changed_meanwhile)?;
    app.write_note(&path, &new, Some(&crab_core::index::hash(&content)), source)
}

pub fn create_task(app: &App, n: &NewTask, source: &str) -> AResult<WriteResult> {
    let text = n.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(bad_req("task text must not be empty"));
    }
    let due = n.due.as_deref().filter(|d| !d.is_empty());
    let start = n.start.as_deref().filter(|d| !d.is_empty());
    let end = n.end.as_deref().filter(|d| !d.is_empty());
    check_date(due, "due", false)?;
    check_time(start, "start", false)?;
    check_time(end, "end", false)?;
    if end.is_some() && start.is_none() {
        return Err(bad_req("end needs a start time"));
    }
    let line = crab_tasks::new_line(&text, due, start, end, n.priority);
    if let Some((path, at, raw)) = &n.parent {
        let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
        if !app.vault.exists(&path) {
            return Err(not_found(&path));
        }
        let content = app.vault.read(&path)?;
        let (new, _) =
            crab_tasks::insert_subtask(&content, *at, raw, &line).ok_or_else(changed_meanwhile)?;
        return app.write_note(&path, &new, Some(&crab_core::index::hash(&content)), source);
    }
    match n.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => app.append(p, &line, None, source),
        None => {
            let daily = app.ensure_period("day", due, source)?;
            app.append(&daily, &line, Some("Tasks"), source)
        }
    }
}

pub fn edit_task(
    app: &App,
    path: &str,
    line: usize,
    raw: &str,
    e: &crab_tasks::Edit,
    today: Option<&str>,
    source: &str,
) -> AResult<WriteResult> {
    let today = client_day(today)?;
    check_date(e.due.as_deref(), "due", true)?;
    check_time(e.start.as_deref(), "start", true)?;
    check_time(e.end.as_deref(), "end", true)?;
    if e.text.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(bad_req("task text must not be empty"));
    }
    if e.start.as_deref() == Some("") && e.end.as_deref().is_some_and(|x| !x.is_empty()) {
        return Err(bad_req("end needs a start time"));
    }
    let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
    if !app.vault.exists(&path) {
        return Err(not_found(&path));
    }
    let content = app.vault.read(&path)?;
    let new = crab_tasks::edit(&content, line, raw, e, &today).ok_or_else(changed_meanwhile)?;
    app.write_note(&path, &new, Some(&crab_core::index::hash(&content)), source)
}

pub fn delete_task(
    app: &App,
    path: &str,
    line: usize,
    raw: &str,
    subtree: bool,
    source: &str,
) -> AResult<WriteResult> {
    let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
    if !app.vault.exists(&path) {
        return Err(not_found(&path));
    }
    let content = app.vault.read(&path)?;
    let new = crab_tasks::delete(&content, line, raw, subtree).ok_or_else(changed_meanwhile)?;
    app.write_note(&path, &new, Some(&crab_core::index::hash(&content)), source)
}
