//! MindCrab Android core. Kotlin talks to one [`MindCrab`] object (UniFFI); it keeps
//! a copy of the vault on the device and syncs it with the server in a few cheap
//! requests: an unchanged vault costs one bodyless `304`, a changed one downloads only
//! the notes whose mtime or size moved.

mod day;
mod error;
mod habits;
mod http;
mod nlp;
mod recur;
mod render;
mod store;
mod tasks;

pub use day::{HabitOp, SmartList};
pub use error::CoreError;

use http::{Client, TreeResult};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use store::{Config, Entry, Pending, State, Store};

uniffi::setup_scaffolding!();

/// Bump when `tasks::parse` learns something new (2: end times and subtasks).
const TASKS_VERSION: u32 = 3;

#[derive(Debug, Clone, uniffi::Record)]
pub struct NoteEntry {
    pub path: String,
    pub title: String,
    /// Seconds since the epoch, as the server reported it.
    pub mtime: i64,
    pub size: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FolderView {
    /// "" for the top level.
    pub folder: String,
    /// Full paths of the folders directly inside, sorted.
    pub folders: Vec<String>,
    pub notes: Vec<NoteEntry>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NoteDoc {
    pub path: String,
    pub title: String,
    pub content: String,
    /// Body HTML (no `<html>` wrapper). Wikilinks are `mindcrab:note?t=<target>`.
    pub html: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct TaskItem {
    pub path: String,
    pub note_title: String,
    pub line: u32,
    pub text: String,
    /// The original line; needed to tick the task.
    pub raw: String,
    pub done: bool,
    /// The day the task belongs to: due, else scheduled, else the daily note's date.
    pub date: Option<String>,
    pub due: Option<String>,
    pub scheduled: Option<String>,
    /// Start `HH:MM`: a leading `09:00 - 10:30`, else the first time in the text.
    pub time: Option<String>,
    /// End `HH:MM` (only from a leading time range).
    pub end: Option<String>,
    pub priority: i32,
    /// Line of the parent task when this is a subtask.
    pub parent_line: Option<u32>,
    /// 0 for a top-level task, 1 for its subtasks, …
    pub depth: u32,
    /// Direct subtasks, and how many of them are done.
    pub subtasks_total: u32,
    pub subtasks_done: u32,
    /// `text` without its `#tags`.
    pub title: String,
    /// Tags without `#`, as written.
    pub tags: Vec<String>,
    /// Recurrence rule (`every week on Monday`) when the task repeats.
    pub recur: Option<String>,
    /// The `✅` date of a done task.
    pub done_date: Option<String>,
}

/// A new task. `date` is `YYYY-MM-DD`; times are `HH:MM` (an end needs a start).
#[derive(Debug, Clone, uniffi::Record)]
pub struct TaskDraft {
    pub text: String,
    pub date: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    /// 3 🔺, 2 ⏫, 1 🔼, 0 none, -1 🔽, -2 ⏬.
    pub priority: i32,
    /// Obsidian Tasks recurrence rule (`every week on Monday`), written as `🔁 …`.
    #[uniffi(default = None)]
    pub recur: Option<String>,
}

/// A change to a task: `None` keeps a part, `Some("")` removes it.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct TaskChange {
    pub text: Option<String>,
    pub date: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub priority: Option<i32>,
    pub done: Option<bool>,
}

/// Points at a task line; `raw` must still match for a change to apply.
#[derive(Debug, Clone, uniffi::Record)]
pub struct TaskRef {
    pub path: String,
    pub line: u32,
    pub raw: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EditResult {
    /// The note that changed.
    pub path: String,
    /// True when the server already has it; false when it waits for the next sync.
    pub sent: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DayView {
    pub date: String,
    /// Open tasks dated before `date`, oldest first.
    pub overdue: Vec<TaskItem>,
    /// Tasks of `date` (done ones included), timed first by time, then by priority.
    pub today: Vec<TaskItem>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncReport {
    /// False when the server answered "nothing changed".
    pub changed: bool,
    pub downloaded: u32,
    pub removed: u32,
    /// Queued changes (ticked tasks, shared notes) sent to the server.
    pub sent: u32,
    pub total: u32,
    pub at: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CoreStatus {
    pub configured: bool,
    pub server_url: String,
    pub last_sync: Option<i64>,
    pub note_count: u32,
    pub pending: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ServerInfo {
    pub version: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CaptureResult {
    pub path: String,
    /// True when the server already has it; false when it waits for the next sync.
    pub sent: bool,
}

#[derive(uniffi::Object)]
pub struct MindCrab {
    store: Store,
    state: Mutex<State>,
    /// One sync at a time (button and daily worker).
    sync_lock: Mutex<()>,
    /// False: changes only go on the device and into the queue (see `set_send_now`).
    send_now: std::sync::atomic::AtomicBool,
    /// One change at a time, from reading a note to saving it. Widget taps run in
    /// parallel; without this the second save overwrote the first tick.
    writes: Mutex<()>,
}

thread_local! {
    static WRITE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Held for the whole of a change; a change that calls another one (a repeating task
/// adding its next copy) reuses the lock it already holds.
pub(crate) struct WriteGuard<'a>(#[allow(dead_code)] Option<std::sync::MutexGuard<'a, ()>>);

impl Drop for WriteGuard<'_> {
    fn drop(&mut self) {
        WRITE_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

impl MindCrab {
    pub(crate) fn write_guard(&self) -> WriteGuard<'_> {
        let nested = WRITE_DEPTH.with(|d| {
            let n = d.get();
            d.set(n + 1);
            n > 0
        });
        if nested {
            WriteGuard(None)
        } else {
            WriteGuard(Some(self.writes.lock().unwrap_or_else(|e| e.into_inner())))
        }
    }
}

/// The task line a queued call points at: the body itself (edit, delete) or its parent
/// (a new subtask).
fn target_of(body: &serde_json::Value) -> Option<&serde_json::Value> {
    let has = |v: &serde_json::Value| v.get("line").is_some() && v.get("raw").is_some();
    if has(body) {
        Some(body)
    } else {
        body.get("parent").filter(|p| has(p))
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Folds case and Turkish/common diacritics so `seker` finds `Şeker`.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ş' => 's',
            'ı' | 'î' | 'ì' | 'í' | 'ï' => 'i',
            'ğ' => 'g',
            'ü' | 'û' | 'ù' | 'ú' => 'u',
            'ö' | 'ô' | 'ò' | 'ó' => 'o',
            'ç' => 'c',
            'â' | 'à' | 'á' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            '\u{307}' => '\0',
            c => c,
        })
        .filter(|c| *c != '\0')
        .collect()
}

fn stem(path: &str) -> &str {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.strip_suffix(".md").unwrap_or(base)
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// A file name for a shared note: no characters the server or other tools refuse.
fn clean_name(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|#^[]\n\r\t".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().trim_matches('.').trim();
    let s: String = s.chars().take(80).collect();
    if s.is_empty() {
        "Paylaşılan".into()
    } else {
        s
    }
}

impl MindCrab {
    fn client(&self) -> Result<Client, CoreError> {
        let c = self.store.load_config();
        if c.server_url.is_empty() || c.token.is_empty() {
            return Err(CoreError::NotConfigured);
        }
        // Older versions also saved http:// addresses.
        check_url(&c.server_url)?;
        Ok(Client::new(&c.server_url, &c.token))
    }

    /// The tasks of one note in file order. An undated subtask takes its parent's day.
    fn task_items(&self, st: &State, path: &str, e: &Entry) -> Vec<TaskItem> {
        let journal_date =
            (parent(path) == st.daily_dir && is_date(stem(path))).then(|| stem(path).to_string());
        let mut out: Vec<TaskItem> = Vec::with_capacity(e.tasks.len());
        let mut by_line: HashMap<usize, usize> = HashMap::new();
        for t in &e.tasks {
            let up = t.parent.and_then(|l| by_line.get(&l).copied());
            let (inherited, depth) = match up {
                Some(i) => (out[i].date.clone(), out[i].depth + 1),
                None => (journal_date.clone(), 0),
            };
            if let Some(i) = up {
                out[i].subtasks_total += 1;
                if t.done {
                    out[i].subtasks_done += 1;
                }
            }
            by_line.insert(t.line, out.len());
            out.push(TaskItem {
                path: path.to_string(),
                note_title: e.title.clone(),
                line: t.line as u32,
                text: t.text.clone(),
                raw: t.raw.clone(),
                done: t.done,
                date: t.due.clone().or_else(|| t.scheduled.clone()).or(inherited),
                due: t.due.clone(),
                scheduled: t.scheduled.clone(),
                time: t.time.clone(),
                end: t.end.clone(),
                priority: t.priority,
                parent_line: t.parent.map(|l| l as u32),
                depth,
                subtasks_total: 0,
                subtasks_done: 0,
                title: day::without_tags(&t.text),
                tags: day::tags_of(&t.text),
                recur: t.recur.clone(),
                done_date: t.done_date.clone(),
            });
        }
        out
    }

    /// Tasks for day lists: top-level ones, plus subtasks with a date of their own
    /// that differs from their parent's (the rest show under their parent).
    fn listed_tasks(&self) -> Vec<TaskItem> {
        let st = self.state.lock().unwrap();
        let mut v = Vec::new();
        for (p, e) in st.notes.iter() {
            let items = self.task_items(&st, p, e);
            for t in &items {
                let own = t.due.is_some() || t.scheduled.is_some();
                let keep = match t.parent_line {
                    None => true,
                    Some(pl) => {
                        own && items
                            .iter()
                            .find(|x| x.line == pl)
                            .is_none_or(|x| x.date != t.date)
                    }
                };
                if keep {
                    v.push(t.clone());
                }
            }
        }
        v
    }

    /// Writes a changed note on the device, keeping its server mtime and size so the
    /// next sync still knows which version it came from.
    fn save_local(&self, st: &mut State, path: &str, content: &str) -> Result<(), CoreError> {
        let (title, mtime, size) = st
            .notes
            .get(path)
            .map(|e| (e.title.clone(), e.mtime, e.size))
            .unwrap_or_else(|| (stem(path).to_string(), -1, 0));
        self.store_note(st, path, &title, content, mtime, size)
    }

    /// Queues a change already made on the device and tries to send it right away.
    fn queue_and_send(&self, op: Pending, path: String) -> Result<EditResult, CoreError> {
        {
            let mut st = self.state.lock().unwrap();
            st.pending.push(op);
            self.store.save_state(&st)?;
        }
        if !self.send_now.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(EditResult { path, sent: false });
        }
        let sent = match self.flush_pending() {
            Ok(_) => self.state.lock().unwrap().pending.is_empty(),
            Err(e) if e.is_network() || matches!(e, CoreError::NotConfigured) => false,
            Err(e) => return Err(e),
        };
        Ok(EditResult { path, sent })
    }

    fn store_note(
        &self,
        st: &mut State,
        path: &str,
        title: &str,
        content: &str,
        mtime: i64,
        size: i64,
    ) -> Result<(), CoreError> {
        self.store.write_note(path, content)?;
        st.notes.insert(
            path.to_string(),
            Entry {
                title: title.to_string(),
                mtime,
                size,
                tasks: tasks::parse(content),
            },
        );
        Ok(())
    }

    /// Sends queued changes in order; stops at the first network failure.
    fn flush(&self, client: &Client) -> Result<u32, CoreError> {
        let mut sent = 0;
        loop {
            let next = self.state.lock().unwrap().pending.first().cloned();
            let Some(op) = next else { break };
            let result = match &op {
                Pending::Toggle {
                    path,
                    line,
                    raw,
                    today,
                } => match client.toggle_task(path, *line, raw, today.as_deref()) {
                    // The server's copy has other line numbers (a daily note it made from
                    // its template, an edit elsewhere): find the same line there once.
                    Err(CoreError::Conflict { .. }) | Err(CoreError::NotFound { .. }) => {
                        let retry = client.note(path).ok().and_then(|n| {
                            tasks::relocate(&n.content, *line as usize, raw, "").filter(|(_, r)| {
                                r.trim_end_matches('\r') == raw.trim_end_matches('\r')
                            })
                        });
                        match retry {
                            Some((l, r)) => {
                                client.toggle_task(path, l as u32, &r, today.as_deref())
                            }
                            None => Err(CoreError::Conflict {
                                msg: "changed".into(),
                            }),
                        }
                    }
                    other => other,
                },
                Pending::Create { path, content } => {
                    self.create_remote(client, path, content).map(|_| ())
                }
                Pending::Line {
                    path,
                    line,
                    raw,
                    new,
                } => write_line(client, path, *line, raw, new),
                Pending::Api {
                    endpoint,
                    body,
                    path,
                } => match client.task_call(endpoint, body) {
                    // Same as a toggle: an edit or delete aimed at a line that moved on
                    // the server is sent again once, at the line where the server has it.
                    Err(CoreError::Conflict { .. }) | Err(CoreError::NotFound { .. })
                        if target_of(body).is_some() =>
                    {
                        let t = target_of(body).unwrap_or(body);
                        let raw = t["raw"].as_str().unwrap_or("").to_string();
                        let line = t["line"].as_u64().unwrap_or(0) as usize;
                        let found = client.note(path).ok().and_then(|n| {
                            tasks::relocate(&n.content, line, &raw, "").filter(|(_, r)| {
                                r.trim_end_matches('\r') == raw.trim_end_matches('\r')
                            })
                        });
                        match found {
                            Some((l, _)) if l != line => {
                                let mut b = body.clone();
                                if b.get("parent").is_some_and(|p| p.get("line").is_some()) {
                                    b["parent"]["line"] = serde_json::json!(l);
                                } else {
                                    b["line"] = serde_json::json!(l);
                                }
                                client.task_call(endpoint, &b)
                            }
                            _ => Err(CoreError::Conflict {
                                msg: "changed".into(),
                            }),
                        }
                    }
                    other => other,
                },
            };
            match result {
                Err(e) if e.is_network() || matches!(e, CoreError::Unauthorized) => return Err(e),
                other => {
                    let mut st = self.state.lock().unwrap();
                    st.pending.remove(0);
                    let path = match &op {
                        Pending::Toggle { path, .. }
                        | Pending::Line { path, .. }
                        | Pending::Create { path, .. }
                        | Pending::Api { path, .. } => path.clone(),
                    };
                    // Sent or refused (the note changed on the server): either way the
                    // server copy is the truth now, so download it again.
                    if let Some(e) = st.notes.get_mut(&path) {
                        e.mtime = -1;
                    }
                    st.etag = None;
                    self.store.save_state(&st)?;
                    if other.is_ok() {
                        sent += 1;
                    }
                }
            }
        }
        Ok(sent)
    }

    /// Creates a note, adding " (2)", " (3)" … when the name is taken.
    fn create_remote(
        &self,
        client: &Client,
        path: &str,
        content: &str,
    ) -> Result<String, CoreError> {
        let base = path.strip_suffix(".md").unwrap_or(path);
        for n in 1..=20 {
            let p = if n == 1 {
                path.to_string()
            } else {
                format!("{base} ({n}).md")
            };
            match client.create_note(&p, content) {
                Err(CoreError::Conflict { .. }) => continue,
                other => return other,
            }
        }
        Err(CoreError::Conflict { msg: path.into() })
    }
}

#[uniffi::export]
impl MindCrab {
    /// `data_dir`: an app-private folder (e.g. `filesDir/mindcrab`).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, CoreError> {
        let store = Store::open(&data_dir)?;
        let mut state = store.load_state();
        if state.tasks_version < TASKS_VERSION {
            for (path, e) in state.notes.iter_mut() {
                if let Ok(c) = store.read_note(path) {
                    e.tasks = tasks::parse(&c);
                }
            }
            state.tasks_version = TASKS_VERSION;
            store.save_state(&state)?;
        }
        Ok(Arc::new(MindCrab {
            store,
            state: Mutex::new(state),
            writes: Mutex::new(()),
            sync_lock: Mutex::new(()),
            send_now: std::sync::atomic::AtomicBool::new(true),
        }))
    }

    /// Keeps the server token encrypted on disk. Call it right after the constructor.
    pub fn set_token_box(&self, token_box: Arc<dyn store::TokenBox>) {
        self.store.set_token_box(token_box);
    }

    /// With `false`, adding, editing and deleting tasks never wait on the network: the
    /// app sends the queue in the background with `flush_pending`. Default `true`.
    pub fn set_send_now(&self, on: bool) {
        self.send_now
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn status(&self) -> CoreStatus {
        let c = self.store.load_config();
        let st = self.state.lock().unwrap();
        CoreStatus {
            configured: !c.server_url.is_empty() && !c.token.is_empty(),
            server_url: c.server_url,
            last_sync: st.last_sync,
            note_count: st.notes.len() as u32,
            pending: st.pending.len() as u32,
        }
    }

    /// Checks the address and token with the server, then saves them. A different
    /// server clears the copy on the device.
    pub fn configure(&self, server_url: String, token: String) -> Result<ServerInfo, CoreError> {
        let mut url = server_url.trim().trim_end_matches('/').to_string();
        if !url.contains("://") {
            url = format!("https://{url}");
        }
        check_url(&url)?;
        let client = Client::new(&url, &token);
        let (version, daily) = client.session()?;
        let old = self.store.load_config();
        if old.server_url != url {
            let _g = self.sync_lock.lock().unwrap();
            self.store.wipe()?;
            *self.state.lock().unwrap() = self.store.load_state();
        }
        self.store.save_config(&Config {
            server_url: url,
            token: token.trim().to_string(),
        })?;
        let mut st = self.state.lock().unwrap();
        st.daily_dir = daily;
        self.store.save_state(&st)?;
        Ok(ServerInfo { version })
    }

    /// Forgets the server and token and clears the copy on the device.
    pub fn sign_out(&self) -> Result<(), CoreError> {
        let _g = self.sync_lock.lock().unwrap();
        self.store.save_config(&Config::default())?;
        self.store.wipe()?;
        *self.state.lock().unwrap() = self.store.load_state();
        Ok(())
    }

    /// Sends queued changes, then brings the device copy up to date.
    pub fn sync(&self) -> Result<SyncReport, CoreError> {
        let _g = self.sync_lock.lock().unwrap();
        let client = self.client()?;
        let sent = self.flush(&client)?;
        let etag = {
            let st = self.state.lock().unwrap();
            // A forced re-download (mtime -1) must not be skipped by a 304.
            let forced = st.notes.values().any(|e| e.mtime < 0);
            if forced || st.notes.is_empty() {
                None
            } else {
                st.etag.clone()
            }
        };
        let (remote, new_etag) = match client.tree(etag.as_deref())? {
            TreeResult::NotModified => {
                let mut st = self.state.lock().unwrap();
                st.last_sync = Some(now());
                self.store.save_state(&st)?;
                return Ok(SyncReport {
                    changed: false,
                    downloaded: 0,
                    removed: 0,
                    sent,
                    total: st.notes.len() as u32,
                    at: now(),
                });
            }
            TreeResult::Changed { notes, etag } => (notes, etag),
        };
        if let Ok((_, daily)) = client.session() {
            self.state.lock().unwrap().daily_dir = daily;
        }
        let remote: Vec<_> = remote
            .into_iter()
            .filter(|n| store::safe_rel(&n.path).is_some())
            .collect();
        let keep: BTreeSet<&str> = remote.iter().map(|n| n.path.as_str()).collect();
        let mut removed = 0;
        {
            let mut st = self.state.lock().unwrap();
            let gone: Vec<String> = st
                .notes
                .keys()
                .filter(|p| !keep.contains(p.as_str()))
                .cloned()
                .collect();
            for p in gone {
                self.store.delete_note(&p);
                st.notes.remove(&p);
                removed += 1;
            }
        }
        let mut downloaded = 0;
        for n in &remote {
            let fresh = {
                let mut st = self.state.lock().unwrap();
                match st.notes.get_mut(&n.path) {
                    Some(e) if e.mtime == n.mtime && e.size == n.size => {
                        e.title = n.title.clone();
                        true
                    }
                    _ => false,
                }
            };
            if fresh {
                continue;
            }
            let body = match client.note(&n.path) {
                Ok(b) => b,
                // Deleted between the list and the download.
                Err(CoreError::NotFound { .. }) => continue,
                Err(e) => {
                    // Keep what was downloaded so far; the next sync continues.
                    let st = self.state.lock().unwrap();
                    self.store.save_state(&st)?;
                    return Err(e);
                }
            };
            let mut st = self.state.lock().unwrap();
            self.store_note(
                &mut st,
                &body.path,
                &body.title,
                &body.content,
                n.mtime,
                n.size,
            )?;
            downloaded += 1;
            if downloaded % 50 == 0 {
                self.store.save_state(&st)?;
            }
        }
        let mut st = self.state.lock().unwrap();
        st.etag = new_etag;
        st.last_sync = Some(now());
        self.store.save_state(&st)?;
        Ok(SyncReport {
            changed: true,
            downloaded,
            removed,
            sent,
            total: st.notes.len() as u32,
            at: now(),
        })
    }

    /// Sends queued changes only (no download). Cheap; returns how many went out.
    pub fn flush_pending(&self) -> Result<u32, CoreError> {
        let _g = self.sync_lock.lock().unwrap();
        let client = self.client()?;
        self.flush(&client)
    }

    pub fn browse(&self, folder: String) -> FolderView {
        let folder = folder.trim_matches('/').to_string();
        let st = self.state.lock().unwrap();
        let mut folders = BTreeSet::new();
        let mut notes = Vec::new();
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        for (path, e) in st.notes.iter() {
            let Some(rest) = path.strip_prefix(&prefix) else {
                continue;
            };
            match rest.split_once('/') {
                Some((sub, _)) => {
                    folders.insert(format!("{prefix}{sub}"));
                }
                None => notes.push(NoteEntry {
                    path: path.clone(),
                    title: e.title.clone(),
                    mtime: e.mtime,
                    size: e.size,
                }),
            }
        }
        notes.sort_by_key(|n| fold(&n.title));
        let mut folders: Vec<String> = folders.into_iter().collect();
        folders.sort_by_key(|f| fold(f));
        FolderView {
            folder,
            folders,
            notes,
        }
    }

    pub fn recent(&self, limit: u32) -> Vec<NoteEntry> {
        let st = self.state.lock().unwrap();
        let mut v: Vec<NoteEntry> = st
            .notes
            .iter()
            .map(|(p, e)| NoteEntry {
                path: p.clone(),
                title: e.title.clone(),
                mtime: e.mtime,
                size: e.size,
            })
            .collect();
        v.sort_by_key(|n| std::cmp::Reverse(n.mtime));
        v.truncate(limit as usize);
        v
    }

    pub fn read_note(&self, path: String) -> Result<NoteDoc, CoreError> {
        let content = self.store.read_note(&path)?;
        let title = self
            .state
            .lock()
            .unwrap()
            .notes
            .get(&path)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| stem(&path).to_string());
        Ok(NoteDoc {
            html: render::to_html(&content),
            path,
            title,
            content,
        })
    }

    /// Finds the note a wikilink points at, like the server: exact path, same folder,
    /// then any note with that name.
    pub fn resolve_link(&self, from: String, target: String) -> Option<String> {
        let t = target
            .split(['#', '^'])
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('/');
        if t.is_empty() {
            return Some(from);
        }
        let with_md = if t.ends_with(".md") {
            t.to_string()
        } else {
            format!("{t}.md")
        };
        let st = self.state.lock().unwrap();
        if st.notes.contains_key(&with_md) {
            return Some(with_md);
        }
        let dir = parent(&from);
        if !dir.is_empty() {
            let sib = format!("{dir}/{with_md}");
            if st.notes.contains_key(&sib) {
                return Some(sib);
            }
        }
        let name = fold(stem(&with_md));
        let mut matches: Vec<&String> = st
            .notes
            .iter()
            .filter(|(p, e)| fold(stem(p)) == name || fold(&e.title) == name)
            .map(|(p, _)| p)
            .collect();
        matches.sort_by_key(|p| p.len());
        matches.first().map(|p| p.to_string())
    }

    /// Search on the device: title matches first, then text.
    pub fn search(&self, query: String, limit: u32) -> Vec<SearchHit> {
        let q = fold(query.trim());
        if q.is_empty() {
            return vec![];
        }
        let notes: Vec<(String, String)> = self
            .state
            .lock()
            .unwrap()
            .notes
            .iter()
            .map(|(p, e)| (p.clone(), e.title.clone()))
            .collect();
        let mut hits: Vec<(u8, SearchHit)> = Vec::new();
        for (path, title) in notes {
            let in_title = fold(&title).contains(&q) || fold(&path).contains(&q);
            let content = self.store.read_note(&path).unwrap_or_default();
            let body = render::strip_frontmatter(&content);
            let folded: Vec<char> = fold(body).chars().collect();
            let qc: Vec<char> = q.chars().collect();
            let pos = folded.windows(qc.len()).position(|w| w == qc.as_slice());
            if !in_title && pos.is_none() {
                continue;
            }
            // `fold` keeps one char per char (bar dropped dots), close enough for a snippet.
            let chars: Vec<char> = body.chars().collect();
            let start = pos.unwrap_or(0).saturating_sub(40).min(chars.len());
            let end = (start + 140).min(chars.len());
            let snippet: String = chars[start..end]
                .iter()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            hits.push((
                if in_title { 0 } else { 1 },
                SearchHit {
                    path,
                    title,
                    snippet,
                },
            ));
        }
        hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.cmp(&b.1.title)));
        hits.into_iter()
            .take(limit as usize)
            .map(|(_, h)| h)
            .collect()
    }

    /// Today's view for the app and the widgets. `today` is `YYYY-MM-DD` in local time.
    pub fn day(&self, today: String) -> DayView {
        let all = self.listed_tasks();
        let mut overdue: Vec<TaskItem> = all
            .iter()
            .filter(|t| !t.done && t.date.as_deref().is_some_and(|d| d < today.as_str()))
            .cloned()
            .collect();
        overdue.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| b.priority.cmp(&a.priority))
        });
        let mut day: Vec<TaskItem> = all
            .into_iter()
            .filter(|t| t.date.as_deref() == Some(today.as_str()))
            .collect();
        sort_day(&mut day);
        DayView {
            date: today,
            overdue,
            today: day,
        }
    }

    /// Tasks dated `from..=to` (inclusive), by date then time.
    pub fn agenda(&self, from: String, to: String, include_done: bool) -> Vec<TaskItem> {
        let mut v: Vec<TaskItem> = self
            .listed_tasks()
            .into_iter()
            .filter(|t| include_done || !t.done)
            .filter(|t| {
                t.date
                    .as_deref()
                    .is_some_and(|d| d >= from.as_str() && d <= to.as_str())
            })
            .collect();
        v.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| time_key(a).cmp(&time_key(b)))
                .then_with(|| b.priority.cmp(&a.priority))
        });
        v
    }

    /// Ticks or unticks a task: on the device at once, on the server now if it can be
    /// reached, otherwise on the next sync. Returns true when the server already has it.
    pub fn toggle_task(
        &self,
        path: String,
        line: u32,
        raw: String,
        today: String,
    ) -> Result<bool, CoreError> {
        let _w = self.write_guard();
        let content = self.store.read_note(&path)?;
        let new = tasks::toggle(&content, line as usize, &raw, &today).ok_or_else(changed)?;
        {
            let mut st = self.state.lock().unwrap();
            self.save_local(&mut st, &path, &new)?;
            let raw = checkbox_first(&mut st, &path, line, &raw);
            st.pending.push(Pending::Toggle {
                path,
                line,
                raw,
                today: Some(today),
            });
            self.store.save_state(&st)?;
        }
        match self.flush_pending() {
            Ok(_) => Ok(self.state.lock().unwrap().pending.is_empty()),
            Err(e) if e.is_network() => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Adds a task to the daily note of `draft.date` (else `today`) under "Tasks", as
    /// the server does: on the device at once, on the server now or on the next sync.
    pub fn add_task(&self, draft: TaskDraft, today: String) -> Result<EditResult, CoreError> {
        let _w = self.write_guard();
        let d = check_draft(&draft)?;
        let date = draft
            .date
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or(today);
        if !is_date(&date) {
            return Err(bad("date must be YYYY-MM-DD"));
        }
        let line = tasks::new_line(
            &d.text,
            draft.date.as_deref().filter(|x| !x.is_empty()),
            d.start.as_deref(),
            d.end.as_deref(),
            draft.priority,
        );
        let mut st = self.state.lock().unwrap();
        let path = format!("{}/{date}.md", st.daily_dir.trim_matches('/'));
        let content = self.store.read_note(&path).ok();
        let new = append_under(content.as_deref(), &date, &line, "Tasks");
        self.save_local(&mut st, &path, &new)?;
        drop(st);
        let body = serde_json::json!({
            "text": d.text,
            "due": draft.date.filter(|x| !x.is_empty()),
            "start": d.start,
            "end": d.end,
            "priority": draft.priority,
        });
        self.queue_and_send(
            Pending::Api {
                endpoint: "/tasks".into(),
                path: path.clone(),
                body,
            },
            path,
        )
    }

    /// Adds a subtask under `parent`, after its last subtask, one level deeper.
    pub fn add_subtask(&self, parent: TaskRef, draft: TaskDraft) -> Result<EditResult, CoreError> {
        let _w = self.write_guard();
        let d = check_draft(&draft)?;
        let line = tasks::new_line(
            &d.text,
            draft.date.as_deref().filter(|x| !x.is_empty()),
            d.start.as_deref(),
            d.end.as_deref(),
            draft.priority,
        );
        let content = self.store.read_note(&parent.path)?;
        let (new, _) = tasks::insert_subtask(&content, parent.line as usize, &parent.raw, &line)
            .ok_or_else(changed)?;
        let praw = {
            let mut st = self.state.lock().unwrap();
            self.save_local(&mut st, &parent.path, &new)?;
            checkbox_first(&mut st, &parent.path, parent.line, &parent.raw)
        };
        let body = serde_json::json!({
            "text": d.text,
            "due": draft.date.filter(|x| !x.is_empty()),
            "start": d.start,
            "end": d.end,
            "priority": draft.priority,
            "parent": {"path": parent.path, "line": parent.line, "raw": praw},
        });
        self.queue_and_send(
            Pending::Api {
                endpoint: "/tasks".into(),
                path: parent.path.clone(),
                body,
            },
            parent.path,
        )
    }

    /// Changes a task's text, day, times, priority or done state.
    pub fn update_task(
        &self,
        task: TaskRef,
        change: TaskChange,
        today: String,
    ) -> Result<EditResult, CoreError> {
        let _w = self.write_guard();
        if change.text.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(bad("task text must not be empty"));
        }
        for d in change.date.iter().filter(|d| !d.is_empty()) {
            if !is_date(d) {
                return Err(bad("date must be YYYY-MM-DD"));
            }
        }
        for t in [&change.start, &change.end].into_iter().flatten() {
            if !t.is_empty() && !is_time(t) {
                return Err(bad("times must be HH:MM"));
            }
        }
        if change.start.as_deref() == Some("")
            && change.end.as_deref().is_some_and(|x| !x.is_empty())
        {
            return Err(bad("end needs a start time"));
        }
        let e = tasks::Edit {
            text: change.text.clone(),
            due: change.date.clone(),
            start: change.start.clone(),
            end: change.end.clone(),
            priority: change.priority,
            done: change.done,
        };
        let content = self.store.read_note(&task.path)?;
        let new =
            tasks::edit(&content, task.line as usize, &task.raw, &e, &today).ok_or_else(changed)?;
        let raw = {
            let mut st = self.state.lock().unwrap();
            self.save_local(&mut st, &task.path, &new)?;
            checkbox_first(&mut st, &task.path, task.line, &task.raw)
        };
        let body = serde_json::json!({
            "path": task.path, "line": task.line, "raw": raw,
            "text": change.text, "due": change.date, "start": change.start,
            "end": change.end, "priority": change.priority, "done": change.done,
            // The phone's day for a `✅` stamp, as for a toggle.
            "today": today,
        });
        self.queue_and_send(
            Pending::Api {
                endpoint: "/tasks/edit".into(),
                path: task.path.clone(),
                body,
            },
            task.path,
        )
    }

    /// Removes a task, with its subtasks when `with_subtasks`.
    pub fn delete_task(&self, task: TaskRef, with_subtasks: bool) -> Result<EditResult, CoreError> {
        let _w = self.write_guard();
        let content = self.store.read_note(&task.path)?;
        let new = tasks::delete(&content, task.line as usize, &task.raw, with_subtasks)
            .ok_or_else(changed)?;
        let raw = {
            let mut st = self.state.lock().unwrap();
            self.save_local(&mut st, &task.path, &new)?;
            checkbox_first(&mut st, &task.path, task.line, &task.raw)
        };
        let body = serde_json::json!({
            "path": task.path, "line": task.line, "raw": raw, "subtree": with_subtasks,
        });
        self.queue_and_send(
            Pending::Api {
                endpoint: "/tasks/delete".into(),
                path: task.path.clone(),
                body,
            },
            task.path,
        )
    }

    /// All subtasks under the task on `line` (any depth), in file order.
    pub fn subtasks(&self, path: String, line: u32) -> Vec<TaskItem> {
        let st = self.state.lock().unwrap();
        let Some(e) = st.notes.get(&path) else {
            return vec![];
        };
        let items = self.task_items(&st, &path, e);
        let mut inside: BTreeSet<u32> = BTreeSet::from([line]);
        items
            .into_iter()
            .filter(|t| {
                let hit = t.parent_line.is_some_and(|p| inside.contains(&p));
                if hit {
                    inside.insert(t.line);
                }
                hit
            })
            .collect()
    }

    /// The task on `line` of `path`, if there is one.
    pub fn task_at(&self, path: String, line: u32) -> Option<TaskItem> {
        let st = self.state.lock().unwrap();
        let e = st.notes.get(&path)?;
        self.task_items(&st, &path, e)
            .into_iter()
            .find(|t| t.line == line)
    }

    /// Finds a task again after its line moved: same text in the same note, the one
    /// closest to `near_line`.
    pub fn find_task(&self, path: String, text: String, near_line: u32) -> Option<TaskItem> {
        let st = self.state.lock().unwrap();
        let e = st.notes.get(&path)?;
        self.task_items(&st, &path, e)
            .into_iter()
            .filter(|t| t.text == text)
            .min_by_key(|t| t.line.abs_diff(near_line))
    }

    /// Tasks that have subtasks ("big tasks"), open ones first, then by day.
    pub fn projects(&self, include_done: bool) -> Vec<TaskItem> {
        let st = self.state.lock().unwrap();
        let mut v: Vec<TaskItem> = st
            .notes
            .iter()
            .flat_map(|(p, e)| self.task_items(&st, p, e))
            .filter(|t| t.subtasks_total > 0 && (include_done || !t.done))
            .collect();
        v.sort_by(|a, b| {
            a.done
                .cmp(&b.done)
                .then_with(|| {
                    a.date
                        .clone()
                        .unwrap_or_else(|| "9999".into())
                        .cmp(&b.date.clone().unwrap_or_else(|| "9999".into()))
                })
                .then_with(|| fold(&a.text).cmp(&fold(&b.text)))
        });
        v
    }

    /// Saves shared text as a new note `Inbox/<title>.md`: on the server now if it can
    /// be reached, otherwise on the next sync.
    pub fn capture(&self, title: String, text: String) -> Result<CaptureResult, CoreError> {
        let _w = self.write_guard();
        let name = clean_name(&title);
        let path = format!("Inbox/{name}.md");
        let content = format!("# {}\n\n{}\n", title.trim(), text.trim());
        if let Ok(client) = self.client() {
            match self.create_remote(&client, &path, &content) {
                Ok(p) => {
                    return Ok(CaptureResult {
                        path: p,
                        sent: true,
                    });
                }
                Err(e) if e.is_network() => {}
                Err(e) => return Err(e),
            }
        } else {
            return Err(CoreError::NotConfigured);
        }
        let mut st = self.state.lock().unwrap();
        // Shown on the device until the server has it; the sync then replaces it.
        if !st.notes.contains_key(&path) {
            self.store_note(&mut st, &path, &name, &content, -1, 0)?;
        }
        st.pending.push(Pending::Create {
            path: path.clone(),
            content,
        });
        self.store.save_state(&st)?;
        Ok(CaptureResult { path, sent: false })
    }
}

fn changed() -> CoreError {
    CoreError::Conflict {
        msg: "the task changed meanwhile, sync and try again".into(),
    }
}

fn bad(msg: &str) -> CoreError {
    CoreError::Server {
        status: 400,
        msg: msg.into(),
    }
}

fn is_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && s[..2].parse::<u32>().is_ok_and(|h| h < 24)
        && s[3..].parse::<u32>().is_ok_and(|m| m < 60)
}

struct Draft {
    text: String,
    start: Option<String>,
    end: Option<String>,
}

fn check_draft(d: &TaskDraft) -> Result<Draft, CoreError> {
    let mut text = d.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(bad("task text must not be empty"));
    }
    // The rule rides in the text, so the server writes the very same line.
    if let Some(r) = d.recur.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        if recur::parse(r).is_none() {
            return Err(bad("unknown repeat rule"));
        }
        text = format!("{text} 🔁 {r}");
    }
    let start = d.start.clone().filter(|x| !x.is_empty());
    let end = d.end.clone().filter(|x| !x.is_empty());
    if [&start, &end].into_iter().flatten().any(|t| !is_time(t)) {
        return Err(bad("times must be HH:MM"));
    }
    if end.is_some() && start.is_none() {
        return Err(bad("end needs a start time"));
    }
    if let Some(dt) = d.date.as_deref().filter(|x| !x.is_empty())
        && !is_date(dt)
    {
        return Err(bad("date must be YYYY-MM-DD"));
    }
    Ok(Draft { text, start, end })
}

/// Adds `line` at the end of the `heading` section (any level), creating the note
/// or the section when missing. The server's copy replaces this on the next sync.
fn append_under(content: Option<&str>, title: &str, line: &str, heading: &str) -> String {
    let Some(content) = content else {
        return format!("# {title}\n\n## {heading}\n\n{line}\n");
    };
    let mut lines: Vec<&str> = content.lines().collect();
    let level = |l: &str| {
        let n = l.chars().take_while(|c| *c == '#').count();
        (1..=6).contains(&n) && l[n..].starts_with(' ')
    };
    let start = lines.iter().position(|l| {
        level(l)
            && l.trim_start_matches('#')
                .trim()
                .eq_ignore_ascii_case(heading)
    });
    let Some(h) = start else {
        let mut s = content.trim_end().to_string();
        s.push_str(&format!("\n\n## {heading}\n\n{line}\n"));
        return s;
    };
    let depth = lines[h].chars().take_while(|c| *c == '#').count();
    let mut end = lines.len();
    for (i, l) in lines.iter().enumerate().skip(h + 1) {
        if level(l) && l.chars().take_while(|c| *c == '#').count() <= depth {
            end = i;
            break;
        }
    }
    let mut at = end;
    while at > h + 1 && lines[at - 1].trim().is_empty() {
        at -= 1;
    }
    if at == h + 1 {
        lines.insert(at, "");
        at += 1;
    }
    lines.insert(at, line);
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

fn time_key(t: &TaskItem) -> String {
    t.time.clone().unwrap_or_else(|| "99:99".into())
}

fn sort_day(v: &mut [TaskItem]) {
    v.sort_by(|a, b| {
        a.done
            .cmp(&b.done)
            .then_with(|| time_key(a).cmp(&time_key(b)))
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| a.text.cmp(&b.text))
    });
}

/// A plain list item shown as a subtask gets its checkbox on the server first (a
/// queued [`Pending::Line`]), so the task call that follows finds a task there.
/// Returns the line to send with that call.
fn checkbox_first(st: &mut State, path: &str, line: u32, raw: &str) -> String {
    if !tasks::is_plain(raw) {
        return raw.to_string();
    }
    let new = tasks::with_checkbox(raw);
    st.pending.push(Pending::Line {
        path: path.to_string(),
        line,
        raw: raw.to_string(),
        new: new.clone(),
    });
    new
}

/// Replaces one line of the server's copy: at `line` when it still reads `raw`, else
/// the nearest line that does. Done already when no line reads `raw` but one reads
/// `new` (sent before); refused otherwise.
fn write_line(
    client: &Client,
    path: &str,
    line: u32,
    raw: &str,
    new: &str,
) -> Result<(), CoreError> {
    let n = client.note(path)?;
    let mut lines: Vec<String> = n.content.split('\n').map(str::to_string).collect();
    let same = |l: &String, want: &str| l.trim_end_matches('\r') == want.trim_end_matches('\r');
    let at = (line as usize).checked_sub(1);
    let idx = at
        .filter(|&i| lines.get(i).is_some_and(|l| same(l, raw)))
        .or_else(|| {
            lines
                .iter()
                .enumerate()
                .filter(|(_, l)| same(l, raw))
                .min_by_key(|(i, _)| i.abs_diff(at.unwrap_or(0)))
                .map(|(i, _)| i)
        });
    let Some(i) = idx else {
        return if lines.iter().any(|l| same(l, new)) {
            Ok(())
        } else {
            Err(CoreError::Conflict {
                msg: "changed".into(),
            })
        };
    };
    let cr = if lines[i].ends_with('\r') { "\r" } else { "" };
    lines[i] = format!("{}{cr}", new.trim_end_matches('\r'));
    let hash = Some(n.hash.as_str()).filter(|h| !h.is_empty());
    client.put_note(path, &lines.join("\n"), hash)
}

/// The token goes along with every request, so only over TLS. Plain http is left for this
/// device itself (a server in Termux, `adb reverse`), where it never reaches a network.
fn check_url(url: &str) -> Result<(), CoreError> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    let host = lower.strip_prefix("http://").map(|r| {
        let authority = r.split(['/', '?', '#', '\\']).next().unwrap_or("");
        match authority.rsplit_once(':') {
            Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
            _ => authority,
        }
    });
    if matches!(host, Some("127.0.0.1" | "localhost" | "[::1]")) {
        return Ok(());
    }
    Err(CoreError::Insecure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_only_travels_encrypted() {
        for ok in [
            "https://notes.example.org",
            "HTTPS://x",
            "http://127.0.0.1:3436",
            "http://localhost",
            "http://[::1]:80/x",
        ] {
            assert!(check_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://notes.example.org",
            "http://192.168.1.5:3436",
            "http://127.0.0.1.example.org",
            "http://localhost@example.org",
            "http://127.0.0.1:80@example.org",
            "HTTP://example.org",
            "ftp://127.0.0.1",
            "",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn folds_turkish() {
        assert_eq!(fold("Şeker İĞNE ılık"), "seker igne ilik");
    }

    #[test]
    fn day_and_browse_from_local_state() {
        let dir = tempfile::tempdir().unwrap();
        let mc = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
        {
            let mut st = mc.state.lock().unwrap();
            mc.store_note(&mut st, "Spor/Plan.md", "Plan", "- [ ] Bench 18.00 📅 2026-12-16\n- [ ] Eski 📅 2026-12-10\n- [ ] Squat 09:00 📅 2026-12-16\n", 1, 10).unwrap();
            mc.store_note(
                &mut st,
                "Journal/2026-12-16.md",
                "2026-12-16",
                "## Tasks\n- [ ] Ödev\n",
                1,
                10,
            )
            .unwrap();
        }
        let d = mc.day("2026-12-16".into());
        let texts: Vec<&str> = d.today.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["Squat 09:00", "Bench 18.00", "Ödev"]);
        assert_eq!(d.overdue.len(), 1);
        let root = mc.browse("".into());
        assert_eq!(root.folders, ["Journal", "Spor"]);
        assert_eq!(
            mc.resolve_link("Journal/2026-12-16.md".into(), "plan".into())
                .as_deref(),
            Some("Spor/Plan.md")
        );
        assert_eq!(mc.search("odev".into(), 5)[0].path, "Journal/2026-12-16.md");
    }

    #[test]
    fn edits_offline_with_subtasks() {
        let dir = tempfile::tempdir().unwrap();
        let mc = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
        let draft = |t: &str, start: Option<&str>, end: Option<&str>| TaskDraft {
            text: t.into(),
            date: None,
            start: start.map(Into::into),
            end: end.map(Into::into),
            priority: 0,
            recur: None,
        };
        let r = mc
            .add_task(
                draft("Sunum", Some("09:00"), Some("10:30")),
                "2026-12-16".into(),
            )
            .unwrap();
        assert_eq!(r.path, "Journal/2026-12-16.md");
        assert!(!r.sent);
        let day = mc.day("2026-12-16".into());
        assert_eq!(day.today.len(), 1);
        let big = day.today[0].clone();
        assert_eq!(big.time.as_deref(), Some("09:00"));
        assert_eq!(big.end.as_deref(), Some("10:30"));
        assert_eq!(big.text, "Sunum");
        let pref = TaskRef {
            path: big.path.clone(),
            line: big.line,
            raw: big.raw.clone(),
        };
        mc.add_subtask(pref.clone(), draft("Slaytlar", None, None))
            .unwrap();
        mc.add_subtask(pref.clone(), draft("Prova", None, None))
            .unwrap();
        let day = mc.day("2026-12-16".into());
        assert_eq!(day.today.len(), 1, "undated subtasks stay under the parent");
        assert_eq!(day.today[0].subtasks_total, 2);
        let subs = mc.subtasks(big.path.clone(), big.line);
        assert_eq!(
            subs.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["Slaytlar", "Prova"]
        );
        assert_eq!(subs[0].date.as_deref(), Some("2026-12-16"));
        assert_eq!(subs[0].depth, 1);
        let s0 = &subs[0];
        mc.update_task(
            TaskRef {
                path: s0.path.clone(),
                line: s0.line,
                raw: s0.raw.clone(),
            },
            TaskChange {
                done: Some(true),
                ..Default::default()
            },
            "2026-12-16".into(),
        )
        .unwrap();
        let p = &mc.projects(false)[0];
        assert_eq!((p.subtasks_done, p.subtasks_total), (1, 2));
        let moved = mc.find_task(big.path.clone(), "Sunum".into(), 99).unwrap();
        mc.update_task(
            TaskRef {
                path: moved.path.clone(),
                line: moved.line,
                raw: moved.raw.clone(),
            },
            TaskChange {
                start: Some("14:00".into()),
                end: Some("15:00".into()),
                date: Some("2026-12-17".into()),
                ..Default::default()
            },
            "2026-12-16".into(),
        )
        .unwrap();
        let ag = mc.agenda("2026-12-17".into(), "2026-12-17".into(), true);
        assert_eq!(ag.len(), 1);
        assert_eq!(ag[0].raw, "- [ ] 14:00 - 15:00 Sunum 📅 2026-12-17");
        let t = mc.task_at(ag[0].path.clone(), ag[0].line).unwrap();
        mc.delete_task(
            TaskRef {
                path: t.path,
                line: t.line,
                raw: t.raw,
            },
            true,
        )
        .unwrap();
        assert!(
            mc.agenda("2026-12-16".into(), "2026-12-17".into(), true)
                .is_empty()
        );
        let content = mc.store.read_note("Journal/2026-12-16.md").unwrap();
        assert_eq!(content, "# 2026-12-16\n\n## Tasks\n\n");
        assert_eq!(mc.status().pending, 6);
    }

    #[test]
    fn appends_under_the_tasks_heading() {
        let c = "# D\n\n## Tasks\n\n- [ ] a\n\n## Notes\ntext\n";
        assert_eq!(
            append_under(Some(c), "D", "- [ ] b", "Tasks"),
            "# D\n\n## Tasks\n\n- [ ] a\n- [ ] b\n\n## Notes\ntext\n"
        );
        assert_eq!(
            append_under(Some("# D\n"), "D", "- [ ] b", "Tasks"),
            "# D\n\n## Tasks\n\n- [ ] b\n"
        );
    }
    /// A tick made offline at 23:59 and sent after midnight keeps the day it was made.
    #[test]
    fn queued_tick_keeps_the_day_it_was_made() {
        let dir = tempfile::tempdir().unwrap();
        let mc = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
        {
            let mut st = mc.state.lock().unwrap();
            mc.store_note(
                &mut st,
                "Journal/2026-12-20.md",
                "2026-12-20",
                "- [ ] Gece işi\n",
                1,
                10,
            )
            .unwrap();
        }
        // No server set up: the tick is made on the device and waits in the queue.
        let _ = mc.toggle_task(
            "Journal/2026-12-20.md".into(),
            1,
            "- [ ] Gece işi".into(),
            "2026-12-20".into(),
        );
        let st = mc.state.lock().unwrap();
        match &st.pending[0] {
            Pending::Toggle { today, .. } => assert_eq!(today.as_deref(), Some("2026-12-20")),
            p => panic!("{p:?}"),
        }
        let body = http::toggle_body(
            "Journal/2026-12-20.md",
            1,
            "- [ ] Gece işi",
            Some("2026-12-20"),
        );
        assert_eq!(body["today"], "2026-12-20");
        assert!(
            http::toggle_body("a.md", 1, "x", None)
                .get("today")
                .is_none()
        );
    }

    /// Queues saved by the version before the day was kept still load (and are sent
    /// without a day, so the server uses its own).
    #[test]
    fn old_queue_without_day_still_loads() {
        let old = r#"{"op":"Toggle","path":"a.md","line":3,"raw":"- [ ] x"}"#;
        let p: Pending = serde_json::from_str(old).unwrap();
        assert!(matches!(p, Pending::Toggle { today: None, .. }));
        let back = serde_json::to_string(&p).unwrap();
        assert!(!back.contains("today"));
    }
    /// Ticking a plain item first gives it its checkbox on the server, then ticks it.
    #[test]
    fn plain_subtask_tick_queues_checkbox_then_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let mc = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
        {
            let mut st = mc.state.lock().unwrap();
            let c = "- [ ] Antrenman\n    - Squat 4×5\n    - Bench 4×6\n";
            mc.store_note(&mut st, "Spor/Antrenman.md", "Antrenman", c, 1, 10)
                .unwrap();
        }
        let big = mc
            .find_task("Spor/Antrenman.md".into(), "Antrenman".into(), 1)
            .unwrap();
        assert_eq!((big.subtasks_done, big.subtasks_total), (0, 2));
        let sub = &mc.subtasks(big.path.clone(), big.line)[0];
        mc.set_done(
            TaskRef {
                path: sub.path.clone(),
                line: sub.line,
                raw: sub.raw.clone(),
            },
            sub.text.clone(),
            true,
            "2026-12-21".into(),
        )
        .unwrap();
        let content = mc.store.read_note("Spor/Antrenman.md").unwrap();
        assert!(
            content.contains("    - [x] Squat 4×5 ✅ 2026-12-21"),
            "{content}"
        );
        let st = mc.state.lock().unwrap();
        match &st.pending[..] {
            [
                Pending::Line { raw, new, .. },
                Pending::Toggle { raw: traw, .. },
            ] => {
                assert_eq!(raw, "    - Squat 4×5");
                assert_eq!(new, "    - [ ] Squat 4×5");
                assert_eq!(traw, "    - [ ] Squat 4×5");
            }
            p => panic!("{p:?}"),
        }
    }
}
