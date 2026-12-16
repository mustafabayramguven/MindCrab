//! Higher-level features built on the core service: AI privacy & scopes, the AI
//! activity feed, fact review, tasks, bases, memory hygiene and canvases.

use crate::app::{AResult, App, AppError, WriteResult};
use crate::scope::{Ignore, Profile, Scope};
use crate::store::{Activity, Connection, PendingFact, TaskRow};
use crate::vault::Vault;
use crate::{bases, note, review, tasks};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub const IGNORE_FILE: &str = ".mcpignore";

/// What one AI connection can see right now.
pub struct AiView {
    pub scope: Scope,
    ignore: Arc<Ignore>,
    private: HashSet<String>,
}

impl AiView {
    pub fn can_read(&self, path: &str) -> bool {
        !self.private.contains(path)
            && !self.ignore.matches(path)
            && self.scope.folder_allowed(path)
    }

    /// Notes below `prefix` hidden by their own frontmatter (`ai: false` …).
    pub fn private_under(&self, prefix: &str) -> Vec<String> {
        self.private
            .iter()
            .filter(|p| p.starts_with(prefix))
            .cloned()
            .collect()
    }

    /// Writable = readable, inside the scope and the connection isn't read-only.
    pub fn can_write(&self, path: &str) -> bool {
        !self.scope.read_only
            && !self.ignore.matches(path)
            && self.scope.folder_allowed(path)
            && !self.private.contains(path)
    }
}

#[derive(Debug, Default, Clone)]
pub struct TaskFilter {
    pub include_done: bool,
    pub due_before: Option<String>,
    pub query: Option<String>,
    pub path: Option<String>,
    /// Only tasks whose day (see [`TaskRow::date`]) is on or after this `YYYY-MM-DD`.
    pub from: Option<String>,
    /// Only tasks whose day is on or before this `YYYY-MM-DD`.
    pub to: Option<String>,
}

/// A task to add (see [`App::create_task`]).
#[derive(Debug, Default, Clone)]
pub struct NewTask {
    pub text: String,
    pub due: Option<String>,
    /// Start time `HH:MM`.
    pub start: Option<String>,
    /// End time `HH:MM` (needs a start).
    pub end: Option<String>,
    pub priority: i32,
    /// Target note; default: the daily note of `due` (or today), under "Tasks".
    pub path: Option<String>,
    /// Add as a subtask of this task: (path, line, raw).
    pub parent: Option<(String, usize, String)>,
}

fn bad_req(m: &str) -> AppError {
    AppError::BadRequest(m.into())
}

/// `YYYY-MM-DD` (empty allowed when `empty_ok`).
fn check_date(d: Option<&str>, what: &str, empty_ok: bool) -> AResult<()> {
    match d {
        None => Ok(()),
        Some("") if empty_ok => Ok(()),
        Some(d) => {
            let ok = d.len() == 10 && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok();
            if ok {
                Ok(())
            } else {
                Err(bad_req(&format!("{what} must be YYYY-MM-DD")))
            }
        }
    }
}

/// `HH:MM`, 00:00–23:59 (empty allowed when `empty_ok`).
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

fn changed_meanwhile() -> AppError {
    AppError::Conflict("the task changed meanwhile — reload and try again".into())
}

/// Fills [`TaskRow::date`]: due, else scheduled, else the parent's day, else the date
/// of the daily note (`<daily_dir>/YYYY-MM-DD.md`).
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
            // Walk up the parents (bounded, in case of a stale index).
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

fn not_found(p: &str) -> AppError {
    AppError::NotFound(format!("note not found: {p}"))
}

impl App {
    // ------------------------------------------------------------ privacy

    pub fn ai_ignore_text(&self) -> String {
        std::fs::read_to_string(self.vault.root().join(IGNORE_FILE)).unwrap_or_default()
    }

    pub fn set_ai_ignore(&self, text: &str) -> AResult<()> {
        use std::io::Write as _;
        static SEQ: AtomicU64 = AtomicU64::new(0);
        if text.len() > 64 * 1024 {
            return Err(AppError::BadRequest("ignore file too large".into()));
        }
        let root = self.vault.root();
        let path = root.join(IGNORE_FILE);
        // Unique temp name in the same folder, then an atomic rename: readers see
        // the old or the new rules, never a half-written file.
        let tmp = root.join(format!(
            "{IGNORE_FILE}.{}-{}.mc-tmp",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        // Hold the cache lock so no reader caches the old rules in between.
        let mut cache = self.ignore_cache.lock().unwrap_or_else(|p| p.into_inner());
        let written = std::fs::File::create(&tmp)
            .and_then(|mut f| {
                f.write_all(text.as_bytes())?;
                f.sync_all()
            })
            .and_then(|_| std::fs::rename(&tmp, &path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            *cache = (None, None);
            return Err(anyhow::Error::from(e).into());
        }
        // Don't rely on the mtime to notice the change (two writes can share a tick).
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        *cache = (mtime, Some(Arc::new(Ignore::parse(text))));
        Ok(())
    }

    /// The note `remember` stores facts about `topic` in (`Memory/<topic>.md`).
    /// Normalises exactly like [`App::remember`]; the MCP layer checks this path
    /// against `.mcpignore` and the connection's folders before writing.
    pub fn memory_topic_path(&self, topic: Option<&str>) -> String {
        let topic = topic
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("Inbox");
        let clean: String = topic
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        format!(
            "{}/{}.md",
            self.settings.memory_dir,
            clean.trim_start_matches('.')
        )
    }

    /// Parsed `.mcpignore`, cached until the file changes.
    pub fn ignore(&self) -> Arc<Ignore> {
        let path = self.vault.root().join(IGNORE_FILE);
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut cache = self.ignore_cache.lock().unwrap_or_else(|p| p.into_inner());
        if cache.0 != mtime || cache.1.is_none() {
            let ig = Arc::new(Ignore::parse(
                &std::fs::read_to_string(&path).unwrap_or_default(),
            ));
            *cache = (mtime, Some(ig));
        }
        cache.1.clone().unwrap()
    }

    pub fn ai_view(&self, scope: Scope) -> AResult<AiView> {
        Ok(AiView {
            scope,
            ignore: self.ignore(),
            private: self.idx().private_paths()?,
        })
    }

    /// Every note hidden from AI clients (frontmatter flag or ignore file).
    pub fn ai_hidden_paths(&self) -> AResult<Vec<String>> {
        let ig = self.ignore();
        let idx = self.idx();
        let private = idx.private_paths()?;
        Ok(idx
            .all_paths()?
            .into_iter()
            .filter(|p| private.contains(p) || ig.matches(p))
            .collect())
    }

    // ------------------------------------------------------------ connections

    pub fn connections(&self) -> AResult<Vec<Connection>> {
        Ok(self.idx().connections()?)
    }

    /// Creates a connection and returns its token (shown once).
    pub fn create_connection(
        &self,
        name: &str,
        read_only: bool,
        profile: Profile,
        folders: &[String],
    ) -> AResult<(i64, String)> {
        let name = clean_name(name)?;
        let folders = clean_folders(folders)?;
        let mut buf = [0u8; 24];
        getrandom::fill(&mut buf).map_err(|e| anyhow::anyhow!("random: {e}"))?;
        let token = format!("mcc_{}", hex::encode(buf));
        let id = self
            .idx()
            .add_connection(&name, &token, read_only, profile, &folders)?;
        Ok((id, token))
    }

    pub fn update_connection(
        &self,
        id: i64,
        name: &str,
        read_only: bool,
        profile: Profile,
        folders: &[String],
    ) -> AResult<()> {
        let ok = self.idx().update_connection(
            id,
            &clean_name(name)?,
            read_only,
            profile,
            &clean_folders(folders)?,
        )?;
        if ok {
            Ok(())
        } else {
            Err(AppError::NotFound("connection not found".into()))
        }
    }

    pub fn delete_connection(&self, id: i64) -> AResult<()> {
        if self.idx().delete_connection(id)? {
            Ok(())
        } else {
            Err(AppError::NotFound("connection not found".into()))
        }
    }

    // ------------------------------------------------------------ activity

    pub fn activity(
        &self,
        ai_only: bool,
        before: Option<i64>,
        limit: usize,
    ) -> AResult<Vec<Activity>> {
        Ok(self.idx().activity(ai_only, before, limit.clamp(1, 200))?)
    }

    /// (before, after) contents around one change.
    pub fn activity_diff(&self, id: i64) -> AResult<Value> {
        let idx = self.idx();
        let a = idx
            .activity_get(id)?
            .ok_or_else(|| AppError::NotFound("activity not found".into()))?;
        let before = match a.rev {
            Some(r) => idx.revision(r)?.map(|(_, c)| c).unwrap_or_default(),
            None => String::new(),
        };
        let after = if a.kind == "delete" {
            String::new()
        } else {
            match idx.content_after(&a.path, a.floor)? {
                Some(c) => c,
                None => self.vault.read(&a.path).unwrap_or_default(),
            }
        };
        let before = if a.kind == "move" {
            after.clone()
        } else {
            before
        };
        Ok(json!({"activity": a, "before": before, "after": after}))
    }

    /// Reverts one change: restores the previous version, removes a created note,
    /// brings back a deleted one or moves a note back.
    pub fn undo_activity(&self, id: i64, source: &str) -> AResult<String> {
        let a = self
            .idx()
            .activity_get(id)?
            .ok_or_else(|| AppError::NotFound("activity not found".into()))?;
        let src = format!("{source} (undo #{id})");
        match a.kind.as_str() {
            "update" => {
                let rev = a
                    .rev
                    .ok_or_else(|| AppError::BadRequest("nothing to restore".into()))?;
                Ok(self.restore_revision(rev, &src)?.path)
            }
            "create" => {
                if self.vault.exists(&a.path) {
                    self.delete_note(&a.path, &src)?;
                }
                Ok(a.path)
            }
            "delete" => {
                let rev = a
                    .rev
                    .ok_or_else(|| AppError::BadRequest("nothing to restore".into()))?;
                let (_, content) = self
                    .idx()
                    .revision(rev)?
                    .ok_or_else(|| AppError::NotFound("revision gone".into()))?;
                Ok(self.write_note(&a.path, &content, None, &src)?.path)
            }
            "move" => {
                let from = a.detail.clone().unwrap_or_default();
                Ok(self.rename_note(&a.path, &from, &src)?.0)
            }
            "artifact" => {
                // An HTML artifact written over MCP: moves it to the trash.
                if self.vault.exists(&a.path) {
                    let _w = self.wlock();
                    self.vault.trash(&a.path)?;
                    self.idx().remove_file(&a.path)?;
                    self.emit("file", &a.path, &src);
                }
                Ok(a.path)
            }
            k => Err(AppError::BadRequest(format!("cannot undo '{k}'"))),
        }
    }

    // ------------------------------------------------------------ fact review

    pub fn pending_facts(&self) -> AResult<Vec<PendingFact>> {
        Ok(self.idx().pending()?)
    }

    /// Saves a pending fact (optionally edited, moved to another topic, or — when it
    /// was queued as a possible contradiction — replacing the similar record).
    pub fn approve_fact(
        &self,
        id: i64,
        edited: Option<&str>,
        topic: Option<&str>,
        replace: bool,
    ) -> AResult<WriteResult> {
        let f = self
            .idx()
            .take_pending(id)?
            .ok_or_else(|| AppError::NotFound("pending fact not found".into()))?;
        let text = edited
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(&f.fact)
            .to_string();
        let topic = topic
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from)
            .or(f.topic.clone());
        let m = |k: &str| f.meta.get(k).and_then(Value::as_str).map(String::from);
        let result_for = |path: String| -> AResult<WriteResult> {
            let hash = crate::index::hash(&self.vault.read(&path).unwrap_or_default());
            Ok(WriteResult {
                path,
                hash,
                created: false,
            })
        };
        if m("action").as_deref() == Some("archive") {
            let target = m("target").unwrap_or_default();
            return match self.archive_record(
                &target,
                m("reason").as_deref(),
                None,
                Profile::Manual,
                &f.source,
            ) {
                Ok(crate::memory::MemOutcome::Archived { path, .. }) => result_for(path),
                Ok(_) => Err(AppError::Conflict("could not archive".into())),
                // The fact is gone or changed: nothing to put back.
                Err(e) => Err(e),
            };
        }
        let input = crate::memory::MemInput {
            fact: text,
            topic: topic.clone(),
            tags: f.tags.clone(),
            kind: m("kind"),
            key: m("key"),
            project: m("project"),
            until: m("until"),
            supersedes: if replace {
                m("similar").or(m("supersedes"))
            } else {
                m("supersedes")
            },
            person: m("person"),
            source: f.source.clone(),
            ..Default::default()
        };
        let put_back = || {
            let _ = self.idx().add_pending_meta(
                &f.source,
                f.topic.as_deref(),
                &f.fact,
                &f.tags,
                &f.meta,
            );
        };
        match self.remember_record(&input, None, Profile::Manual, true) {
            Ok(
                crate::memory::MemOutcome::Saved { path, .. }
                | crate::memory::MemOutcome::Archived { path, .. },
            ) => result_for(path),
            Ok(crate::memory::MemOutcome::Duplicate { id }) => {
                let path = self
                    .idx()
                    .memory_by_id(&id)?
                    .into_iter()
                    .next()
                    .map(|r| r.path)
                    .unwrap_or_else(|| self.memory_topic_path(topic.as_deref()));
                result_for(path)
            }
            Ok(crate::memory::MemOutcome::Queued { .. }) => {
                put_back();
                Err(AppError::Conflict("could not save the fact".into()))
            }
            Err(e) => {
                // Put it back so nothing is lost.
                put_back();
                Err(e)
            }
        }
    }

    pub fn reject_fact(&self, id: i64) -> AResult<()> {
        self.idx()
            .take_pending(id)?
            .ok_or_else(|| AppError::NotFound("pending fact not found".into()))?;
        Ok(())
    }

    // ------------------------------------------------------------ tasks

    pub fn tasks(&self, f: &TaskFilter, view: Option<&AiView>) -> AResult<Vec<TaskRow>> {
        let q = f.query.as_deref().map(str::to_lowercase);
        // Done parents still give their subtasks a day, so read them all first.
        let mut rows = self.idx().tasks(true)?;
        fill_dates(&mut rows, &self.settings.daily_dir);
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
            // `can_read` covers `.mcpignore`; the row's own flag is checked too.
            .filter(|t| view.is_none_or(|v| !t.private && v.can_read(&t.path)))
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
        &self,
        path: &str,
        line: usize,
        raw: &str,
        source: &str,
    ) -> AResult<WriteResult> {
        let path = Vault::clean_note(path).map_err(|e| AppError::BadRequest(e.to_string()))?;
        if !self.vault.exists(&path) {
            return Err(not_found(&path));
        }
        let content = self.vault.read(&path)?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let new = tasks::toggle(&content, line, raw, &today).ok_or_else(|| {
            AppError::Conflict("the task changed meanwhile — reload and try again".into())
        })?;
        self.write_note(&path, &new, Some(&crate::index::hash(&content)), source)
    }

    /// Adds `- [ ] text 📅 due` to a note (default: today's journal, under "Tasks").
    pub fn add_task(
        &self,
        text: &str,
        due: Option<&str>,
        path: Option<&str>,
        source: &str,
    ) -> AResult<WriteResult> {
        let text = text.trim().replace('\n', " ");
        if text.is_empty() {
            return Err(AppError::BadRequest("task text must not be empty".into()));
        }
        if let Some(d) = due.filter(|d| !d.is_empty()) {
            chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .map_err(|_| AppError::BadRequest("due must be YYYY-MM-DD".into()))?;
        }
        let line = match due.filter(|d| !d.is_empty()) {
            Some(d) => format!("- [ ] {text} 📅 {d}"),
            None => format!("- [ ] {text}"),
        };
        match path.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => self.append(p, &line, None, source),
            None => {
                let daily = self.ensure_daily(None, source)?;
                self.append(&daily, &line, Some("Tasks"), source)
            }
        }
    }

    /// Adds a task with optional time range and priority, as a subtask, into a note,
    /// or under "Tasks" of the daily note of its due date (today without one).
    pub fn create_task(&self, n: &NewTask, source: &str) -> AResult<WriteResult> {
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
        let line = tasks::new_line(&text, due, start, end, n.priority);
        if let Some((path, at, raw)) = &n.parent {
            let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
            if !self.vault.exists(&path) {
                return Err(not_found(&path));
            }
            let content = self.vault.read(&path)?;
            let (new, _) =
                tasks::insert_subtask(&content, *at, raw, &line).ok_or_else(changed_meanwhile)?;
            return self.write_note(&path, &new, Some(&crate::index::hash(&content)), source);
        }
        match n.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => self.append(p, &line, None, source),
            None => {
                let daily = self.ensure_period("day", due, source)?;
                self.append(&daily, &line, Some("Tasks"), source)
            }
        }
    }

    /// Rewrites one task (text, due date, times, priority, done) if its line still
    /// equals `raw`.
    pub fn edit_task(
        &self,
        path: &str,
        line: usize,
        raw: &str,
        e: &tasks::Edit,
        source: &str,
    ) -> AResult<WriteResult> {
        check_date(e.due.as_deref(), "due", true)?;
        check_time(e.start.as_deref(), "start", true)?;
        check_time(e.end.as_deref(), "end", true)?;
        if e.text.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(bad_req("task text must not be empty"));
        }
        // Without a start time an end is dropped (see `tasks::edit`).
        if e.start.as_deref() == Some("") && e.end.as_deref().is_some_and(|x| !x.is_empty()) {
            return Err(bad_req("end needs a start time"));
        }
        let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
        if !self.vault.exists(&path) {
            return Err(not_found(&path));
        }
        let content = self.vault.read(&path)?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let new = tasks::edit(&content, line, raw, e, &today).ok_or_else(changed_meanwhile)?;
        self.write_note(&path, &new, Some(&crate::index::hash(&content)), source)
    }

    /// Removes one task (with its subtasks when `subtree`) if its line still equals `raw`.
    pub fn delete_task(
        &self,
        path: &str,
        line: usize,
        raw: &str,
        subtree: bool,
        source: &str,
    ) -> AResult<WriteResult> {
        let path = Vault::clean_note(path).map_err(|e| bad_req(&e.to_string()))?;
        if !self.vault.exists(&path) {
            return Err(not_found(&path));
        }
        let content = self.vault.read(&path)?;
        let new = tasks::delete(&content, line, raw, subtree).ok_or_else(changed_meanwhile)?;
        self.write_note(&path, &new, Some(&crate::index::hash(&content)), source)
    }

    // ------------------------------------------------------------ bases

    pub fn base_query(
        &self,
        spec: &bases::Spec,
        view: Option<&AiView>,
    ) -> AResult<bases::BaseResult> {
        let (metas, tags) = {
            let idx = self.idx();
            (idx.all_meta()?, idx.tags_by_path()?)
        };
        // Cheap pre-filters with the same rules as `bases::run`, so only candidate
        // rows get their frontmatter JSON parsed.
        let folder = spec
            .from
            .as_deref()
            .map(|f| f.trim_matches('/'))
            .filter(|f| !f.is_empty())
            .map(|f| format!("{f}/"));
        let tag = spec
            .tag
            .as_deref()
            .map(|t| t.trim_start_matches('#').to_lowercase());
        let tag_prefix = tag.as_ref().map(|t| format!("{t}/"));
        let empty = Vec::new();
        let parsed: Vec<(String, String, serde_json::Map<String, Value>, i64)> = metas
            .into_iter()
            // `can_read` covers `.mcpignore`; the row's own flag is checked too.
            .filter(|(p, _, _, _, private)| view.is_none_or(|v| !*private && v.can_read(p)))
            .filter(|(p, ..)| folder.as_ref().is_none_or(|f| p.starts_with(f.as_str())))
            .filter(|(p, ..)| {
                tag.as_ref().zip(tag_prefix.as_ref()).is_none_or(|(t, tp)| {
                    tags.get(p)
                        .unwrap_or(&empty)
                        .iter()
                        .any(|x| x == t || x.starts_with(tp.as_str()))
                })
            })
            .map(|(p, t, fm, m, _)| (p, t, serde_json::from_str(&fm).unwrap_or_default(), m))
            .collect();
        let rows: Vec<bases::Row> = parsed
            .iter()
            .map(|(p, t, fm, m)| bases::Row {
                path: p,
                title: t,
                mtime: *m,
                tags: tags.get(p).unwrap_or(&empty),
                fm,
            })
            .collect();
        bases::run(spec, &rows).map_err(AppError::BadRequest)
    }

    // ------------------------------------------------------------ memory hygiene

    pub fn memory_review(&self, view: Option<&AiView>) -> AResult<Value> {
        let notes = self
            .idx()
            .list(Some(&self.settings.memory_dir), false, 10_000)?;
        let mut all = Vec::new();
        for n in notes {
            if view.is_some_and(|v| !v.can_read(&n.path)) {
                continue;
            }
            if let Ok(c) = self.vault.read(&n.path) {
                all.extend(review::facts(&n.path, &c));
            }
        }
        let dups = review::duplicates(&all, 0.6, 50);
        let cutoff = (chrono::Local::now() - chrono::Duration::days(180))
            .format("%Y-%m-%d")
            .to_string();
        let old: Vec<&review::Fact> = all
            .iter()
            .filter(|f| f.date.as_deref().is_some_and(|d| d < cutoff.as_str()))
            .take(50)
            .collect();
        let stale = self.memory_stale(view, 50)?;
        Ok(json!({"facts": all.len(), "duplicates": dups, "old": old, "stale": stale}))
    }

    /// Removes one exact line (e.g. a duplicate fact) from a note.
    pub fn remove_line(
        &self,
        path: &str,
        line: usize,
        raw: &str,
        source: &str,
    ) -> AResult<WriteResult> {
        let path = Vault::clean_note(path).map_err(|e| AppError::BadRequest(e.to_string()))?;
        let content = self.vault.read(&path).map_err(|_| not_found(&path))?;
        let mut lines: Vec<&str> = content.split('\n').collect();
        let i = line.checked_sub(1).filter(|i| {
            lines.get(*i).map(|l| l.trim_end_matches('\r')) == Some(raw.trim_end_matches('\r'))
        });
        let Some(i) = i else {
            return Err(AppError::Conflict(
                "the line changed meanwhile — reload and try again".into(),
            ));
        };
        lines.remove(i);
        self.write_note(
            &path,
            &lines.join("\n"),
            Some(&crate::index::hash(&content)),
            source,
        )
    }

    // ------------------------------------------------------------ previews & canvases

    pub fn preview(&self, path: &str, anchor: Option<&str>) -> AResult<String> {
        const MAX_CHARS: usize = 4000;
        let path = self.find_note(path)?;
        let content = self.vault.read(&path)?;
        // `keep` = bytes of frontmatter left in front of the text: it doesn't count
        // towards the limit and stays whole, so `render` strips it as usual
        // instead of showing a block that was cut in half.
        let (md, keep) = match anchor
            .filter(|a| !a.is_empty())
            .and_then(|a| crate::render::section(&content, a))
        {
            Some(s) => (s, 0), // sections come without frontmatter
            None => {
                // The body is the tail of the content.
                let body = note::split_frontmatter(&content).1.len();
                let keep = content.len().saturating_sub(body);
                let keep = if content.is_char_boundary(keep) {
                    keep
                } else {
                    0
                };
                (content, keep)
            }
        };
        // Keep hover cards small; cut on a char boundary.
        let end = md[keep..]
            .char_indices()
            .nth(MAX_CHARS)
            .map_or(md.len(), |(i, _)| keep + i);
        self.render(&path, &md[..end])
    }

    pub fn read_canvas(&self, path: &str) -> AResult<String> {
        let p = canvas_path(path)?;
        if !self.vault.abs(&p).is_file() {
            return Ok(r#"{"nodes":[],"edges":[]}"#.into());
        }
        Ok(self.vault.read(&p)?)
    }

    pub fn write_canvas(&self, path: &str, content: &str, source: &str) -> AResult<String> {
        let p = canvas_path(path)?;
        let v: Value = serde_json::from_str(content)
            .map_err(|e| AppError::BadRequest(format!("invalid canvas JSON: {e}")))?;
        if !v.get("nodes").is_some_and(Value::is_array) {
            return Err(AppError::BadRequest("canvas needs a 'nodes' array".into()));
        }
        if content.len() > crate::vault::MAX_NOTE_BYTES {
            return Err(AppError::BadRequest("canvas too large".into()));
        }
        let _w = self.wlock();
        let pretty = serde_json::to_string_pretty(&v).map_err(anyhow::Error::from)?;
        self.vault.write(&p, pretty.as_bytes())?;
        if let Some(m) = self.vault.meta(&p) {
            let idx = self.idx();
            idx.upsert_file(&p, m.size as i64, m.mtime)?;
            if let Some((d, _)) = p.rsplit_once('/') {
                idx.add_folder(d)?;
            }
            idx.log_activity(source, "update", &p, None, None)?;
        }
        Ok(p)
    }

    pub fn canvases(&self) -> AResult<Vec<String>> {
        Ok(self
            .idx()
            .all_file_paths()?
            .into_iter()
            .filter(|p| p.to_lowercase().ends_with(".canvas"))
            .collect())
    }

    /// Small shared helper for the MCP layer.
    pub fn title_of(&self, path: &str) -> String {
        self.idx()
            .title_mtime_tags(path)
            .ok()
            .flatten()
            .map(|t| t.0)
            .unwrap_or_else(|| note::stem(path).to_string())
    }
}

fn canvas_path(path: &str) -> AResult<String> {
    let mut p = Vault::clean(path).map_err(|e| AppError::BadRequest(e.to_string()))?;
    if !p.to_lowercase().ends_with(".canvas") {
        p.push_str(".canvas");
    }
    Ok(p)
}

fn clean_name(name: &str) -> AResult<String> {
    let n: String = name
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'))
        .take(40)
        .collect();
    if n.trim().is_empty() {
        return Err(AppError::BadRequest("name must not be empty".into()));
    }
    Ok(n.trim().replace(' ', "-").to_lowercase())
}

fn clean_folders(folders: &[String]) -> AResult<Vec<String>> {
    folders
        .iter()
        .map(|f| f.trim().trim_matches('/'))
        .filter(|f| !f.is_empty())
        .map(|f| Vault::clean(f).map_err(|e| AppError::BadRequest(e.to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Settings;

    fn app() -> (tempfile::TempDir, App) {
        let d = tempfile::tempdir().unwrap();
        let a = App::open(d.path(), None, Settings::default()).unwrap();
        (d, a)
    }

    #[test]
    fn calendar_task_writes() {
        let (_d, a) = app();
        let one = |path: &str, text: &str| {
            a.tasks(
                &TaskFilter {
                    include_done: true,
                    ..Default::default()
                },
                None,
            )
            .unwrap()
            .into_iter()
            .find(|t| t.path == path && t.text == text)
            .unwrap()
        };
        // Dated, no path: under "Tasks" of that day's daily note.
        let r = a
            .create_task(
                &NewTask {
                    text: "Toplantı".into(),
                    due: Some("2026-12-18".into()),
                    start: Some("09:00".into()),
                    end: Some("10:30".into()),
                    priority: 2,
                    ..Default::default()
                },
                "web",
            )
            .unwrap();
        assert_eq!(r.path, "Journal/2026-12-18.md");
        let c = a.vault.read(&r.path).unwrap();
        assert!(
            c.contains("## Tasks\n\n- [ ] 09:00 - 10:30 Toplantı ⏫ 📅 2026-12-18\n"),
            "{c}"
        );
        let big = one(&r.path, "Toplantı");
        assert_eq!(big.time.as_deref(), Some("09:00"));
        assert_eq!(big.end.as_deref(), Some("10:30"));
        assert_eq!(big.date.as_deref(), Some("2026-12-18"));
        // Subtasks inherit the parent's day.
        for t in ["Gündem", "Notlar"] {
            a.create_task(
                &NewTask {
                    text: t.into(),
                    parent: Some((big.path.clone(), big.line as usize, big.raw.clone())),
                    ..Default::default()
                },
                "web",
            )
            .unwrap();
        }
        let sub = one(&r.path, "Notlar");
        assert_eq!(sub.parent, Some(big.line));
        assert_eq!(sub.date.as_deref(), Some("2026-12-18"));
        assert!(
            a.vault
                .read(&r.path)
                .unwrap()
                .contains("⏫ 📅 2026-12-18\n    - [ ] Gündem\n    - [ ] Notlar\n")
        );
        // Range filter.
        let range = |from: &str, to: &str| {
            a.tasks(
                &TaskFilter {
                    include_done: true,
                    from: Some(from.into()),
                    to: Some(to.into()),
                    ..Default::default()
                },
                None,
            )
            .unwrap()
            .len()
        };
        assert_eq!(range("2026-12-18", "2026-12-18"), 3);
        assert_eq!(range("2026-12-19", "2026-12-31"), 0);
        // A stale raw is a conflict; bad values are rejected.
        let stale = a.edit_task(
            &big.path,
            big.line as usize,
            "- [ ] x",
            &tasks::Edit::default(),
            "web",
        );
        assert!(matches!(stale, Err(AppError::Conflict(_))));
        for e in [
            tasks::Edit {
                due: Some("18.12.2026".into()),
                ..Default::default()
            },
            tasks::Edit {
                start: Some("24:00".into()),
                ..Default::default()
            },
            tasks::Edit {
                end: Some("9:00".into()),
                ..Default::default()
            },
            tasks::Edit {
                text: Some("  ".into()),
                ..Default::default()
            },
        ] {
            let r = a.edit_task(&big.path, big.line as usize, &big.raw, &e, "web");
            assert!(matches!(r, Err(AppError::BadRequest(_))), "{e:?}");
        }
        // Move to another day and time.
        a.edit_task(
            &big.path,
            big.line as usize,
            &big.raw,
            &tasks::Edit {
                due: Some("2026-12-19".into()),
                start: Some("14:00".into()),
                end: Some("15:00".into()),
                ..Default::default()
            },
            "web",
        )
        .unwrap();
        let moved = one(&r.path, "Toplantı");
        assert_eq!(moved.raw, "- [ ] 14:00 - 15:00 Toplantı ⏫ 📅 2026-12-19");
        assert_eq!(range("2026-12-19", "2026-12-19"), 3);
        // Delete with the subtree.
        a.delete_task(&moved.path, moved.line as usize, &moved.raw, true, "web")
            .unwrap();
        assert_eq!(range("2026-12-01", "2026-12-31"), 0);
        // Undated, no path: today's daily note.
        let r = a
            .create_task(
                &NewTask {
                    text: "Süt".into(),
                    ..Default::default()
                },
                "web",
            )
            .unwrap();
        assert_eq!(r.path, a.daily_path(None).unwrap());
        let bad = a.create_task(
            &NewTask {
                text: "x".into(),
                end: Some("10:00".into()),
                ..Default::default()
            },
            "web",
        );
        assert!(matches!(bad, Err(AppError::BadRequest(_))));
    }

    #[test]
    fn privacy_view() {
        let (_d, a) = app();
        a.write_note("Açık.md", "x", None, "t").unwrap();
        a.write_note("Gizli.md", "---\nai: false\n---\nsır", None, "t")
            .unwrap();
        a.write_note("Özel/Not.md", "y", None, "t").unwrap();
        a.write_note("Projeler/P.md", "z", None, "t").unwrap();
        a.set_ai_ignore("Özel/\n").unwrap();
        let v = a.ai_view(Scope::full("x", false, false)).unwrap();
        assert!(v.can_read("Açık.md"));
        assert!(!v.can_read("Gizli.md"));
        assert!(!v.can_read("Özel/Not.md"));
        let mut hidden = a.ai_hidden_paths().unwrap();
        hidden.sort();
        assert_eq!(hidden, vec!["Gizli.md", "Özel/Not.md"]);
        let s = Scope {
            name: "g".into(),
            read_only: true,
            review: false,
            auto_capture: false,
            profile: Profile::Manual,
            folders: vec!["Projeler".into()],
        };
        let v = a.ai_view(s).unwrap();
        assert!(v.can_read("Projeler/P.md") && !v.can_write("Projeler/P.md"));
        assert!(!v.can_read("Açık.md"));
    }

    #[test]
    fn ai_ignore_applies_at_once() {
        let (d, a) = app();
        a.write_note("A/n.md", "x", None, "t").unwrap();
        a.write_note("B/n.md", "y", None, "t").unwrap();
        // Same-size rewrites in quick succession (possibly within one mtime tick).
        for (rules, hidden) in [("A/\n", "A/n.md"), ("B/\n", "B/n.md"), ("A/\n", "A/n.md")] {
            a.set_ai_ignore(rules).unwrap();
            let v = a.ai_view(Scope::full("x", false, false)).unwrap();
            assert!(!v.can_read(hidden), "{rules}");
            assert_eq!(a.ai_hidden_paths().unwrap(), vec![hidden.to_string()]);
        }
        assert_eq!(a.ai_ignore_text(), "A/\n");
        let leftovers: Vec<String> = std::fs::read_dir(d.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".mc-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn memory_topic_path_matches_remember() {
        let (_d, a) = app();
        for topic in [
            None,
            Some("   "),
            Some("Sunucular"),
            Some("  Kişiler  "),
            Some("a/b\\c"),
            Some("..gizli"),
            Some(".a/.b"),
            Some("x:y*z?\"<>|"),
        ] {
            let r = a.remember("bir bilgi", topic, &[], "mcp:t").unwrap();
            assert_eq!(r.path, a.memory_topic_path(topic), "{topic:?}");
        }
    }

    #[test]
    fn preview_skips_frontmatter() {
        let (_d, a) = app();
        let fm = format!("---\nnot: {}\n---\n", "çok-uzun-özellik ".repeat(400));
        let body = format!("# Başlık\n\n{}", "ş".repeat(5000));
        a.write_note("Uzun.md", &format!("{fm}{body}"), None, "t")
            .unwrap();
        let html = a.preview("Uzun", None).unwrap();
        assert!(!html.contains("çok-uzun-özellik"), "frontmatter leaked");
        assert!(html.contains("Başlık"));
        let n = html.matches('ş').count();
        assert!((3900..=4000).contains(&n), "{n}");
    }

    #[test]
    fn base_prefilters_keep_results() {
        let (_d, a) = app();
        a.write_note("Kitap/A.md", "---\ntags: [kitap]\n---\n", None, "t")
            .unwrap();
        a.write_note("Kitap/B.md", "---\ntags: [kitap/roman]\n---\n", None, "t")
            .unwrap();
        a.write_note("Kitaplık.md", "---\ntags: [kitap]\n---\n", None, "t")
            .unwrap();
        a.write_note("C.md", "---\ntags: [diğer]\n---\n", None, "t")
            .unwrap();
        let total = |y: &str| {
            a.base_query(&bases::parse_spec(y).unwrap(), None)
                .unwrap()
                .total
        };
        assert_eq!(total("tag: kitap"), 3);
        assert_eq!(total("tag: '#kitap'"), 3);
        assert_eq!(total("from: Kitap"), 2);
        assert_eq!(total("from: /Kitap/\ntag: kitap"), 2);
        assert_eq!(total("from: Kitap\ntag: diğer"), 0);
        assert_eq!(total("where: has tags"), 4);
    }

    #[test]
    fn activity_diff_and_undo() {
        let (_d, a) = app();
        a.write_note("N.md", "v1", None, "web").unwrap();
        a.write_note("N.md", "v2", None, "mcp:claude").unwrap();
        a.write_note("N.md", "v3", None, "web").unwrap();
        let acts = a.activity(true, None, 10).unwrap();
        assert_eq!(acts.len(), 1);
        let d = a.activity_diff(acts[0].id).unwrap();
        assert_eq!(d["before"], "v1");
        assert_eq!(d["after"], "v2");
        a.undo_activity(acts[0].id, "web").unwrap();
        assert_eq!(a.read_note("N.md").unwrap().content, "v1");

        a.write_note("Yeni.md", "ai yazdı", None, "mcp:gemini")
            .unwrap();
        let c = a.activity(true, None, 1).unwrap()[0].clone();
        assert_eq!(c.kind, "create");
        assert_eq!(a.activity_diff(c.id).unwrap()["after"], "ai yazdı");
        a.undo_activity(c.id, "web").unwrap();
        assert!(!a.vault.exists("Yeni.md"));

        a.delete_note("N.md", "mcp:claude").unwrap();
        let del = a.activity(true, None, 1).unwrap()[0].clone();
        assert_eq!(del.kind, "delete");
        a.undo_activity(del.id, "web").unwrap();
        assert_eq!(a.read_note("N.md").unwrap().content, "v1");

        a.rename_note("N.md", "Taşındı.md", "mcp:claude").unwrap();
        let mv = a.activity(true, None, 1).unwrap()[0].clone();
        assert_eq!(mv.kind, "move");
        a.undo_activity(mv.id, "web").unwrap();
        assert!(a.vault.exists("N.md"));
    }

    #[test]
    fn review_queue_tasks_bases() {
        let (_d, a) = app();
        let input = crate::memory::MemInput {
            fact: "Kahve sever".into(),
            topic: Some("Tercihler".into()),
            source: "mcp:x".into(),
            ..Default::default()
        };
        let o = a
            .remember_record(&input, None, Profile::Review, false)
            .unwrap();
        let crate::memory::MemOutcome::Queued { pending_id, .. } = o else {
            panic!("{o:?}")
        };
        assert!(!a.vault.exists("Memory/Tercihler.md"));
        a.approve_fact(pending_id, Some("Şekersiz kahve sever"), None, false)
            .unwrap();
        assert!(
            a.read_note("Memory/Tercihler.md")
                .unwrap()
                .content
                .contains("Şekersiz kahve sever")
        );
        assert!(a.pending_facts().unwrap().is_empty());

        a.add_task("Fatura öde", Some("2026-12-01"), None, "web")
            .unwrap();
        let t = a.tasks(&TaskFilter::default(), None).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].due.as_deref(), Some("2026-12-01"));
        a.toggle_task(&t[0].path, t[0].line as usize, &t[0].raw, "web")
            .unwrap();
        assert!(a.tasks(&TaskFilter::default(), None).unwrap().is_empty());
        assert_eq!(
            a.tasks(
                &TaskFilter {
                    include_done: true,
                    ..Default::default()
                },
                None
            )
            .unwrap()
            .len(),
            1
        );

        a.write_note("Kitap/A.md", "---\npuan: 5\n---\n", None, "t")
            .unwrap();
        a.write_note("Kitap/B.md", "---\npuan: 2\nai: false\n---\n", None, "t")
            .unwrap();
        let spec = bases::parse_spec("from: Kitap\nsort: -puan").unwrap();
        assert_eq!(a.base_query(&spec, None).unwrap().total, 2);
        let v = a.ai_view(Scope::full("x", false, false)).unwrap();
        assert_eq!(a.base_query(&spec, Some(&v)).unwrap().total, 1);
    }

    #[test]
    fn memory_cleanup_and_canvas() {
        let (_d, a) = app();
        a.remember("Oracle sunucusu 1 GB RAM", Some("Sunucular"), &[], "mcp:a")
            .unwrap();
        a.remember(
            "Oracle sunucusunda 1 GB RAM var",
            Some("Sunucular"),
            &[],
            "mcp:b",
        )
        .unwrap();
        let r = a.memory_review(None).unwrap();
        assert_eq!(r["duplicates"].as_array().unwrap().len(), 1);
        let dup = &r["duplicates"][0]["b"];
        a.remove_line(
            dup["path"].as_str().unwrap(),
            dup["line"].as_u64().unwrap() as usize,
            dup["raw"].as_str().unwrap(),
            "web",
        )
        .unwrap();
        assert_eq!(a.memory_review(None).unwrap()["facts"], 1);

        let p = a.write_canvas("Pano", r#"{"nodes":[{"id":"1","type":"text","text":"hi","x":0,"y":0,"width":100,"height":50}],"edges":[]}"#, "web").unwrap();
        assert_eq!(p, "Pano.canvas");
        assert!(a.read_canvas("Pano.canvas").unwrap().contains("\"hi\""));
        assert!(a.write_canvas("X", "{}", "web").is_err());
        assert_eq!(a.canvases().unwrap(), vec!["Pano.canvas"]);
    }
}
