//! MindCrab Android core. Kotlin talks to one [`MindCrab`] object (UniFFI); it keeps
//! a copy of the vault on the device and syncs it with the server in a few cheap
//! requests: an unchanged vault costs one bodyless `304`, a changed one downloads only
//! the notes whose mtime or size moved.

mod error;
mod http;
mod render;
mod store;
mod tasks;

pub use error::CoreError;

use http::{Client, TreeResult};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use store::{Config, Entry, Pending, State, Store};

uniffi::setup_scaffolding!();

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
    /// `HH:MM` when the text names a time.
    pub time: Option<String>,
    pub priority: i32,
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
        Ok(Client::new(&c.server_url, &c.token))
    }

    fn task_items(&self, st: &State, path: &str, e: &Entry) -> Vec<TaskItem> {
        let journal_date =
            (parent(path) == st.daily_dir && is_date(stem(path))).then(|| stem(path).to_string());
        e.tasks
            .iter()
            .map(|t| TaskItem {
                path: path.to_string(),
                note_title: e.title.clone(),
                line: t.line,
                text: t.text.clone(),
                raw: t.raw.clone(),
                done: t.done,
                date: t
                    .due
                    .clone()
                    .or_else(|| t.scheduled.clone())
                    .or_else(|| journal_date.clone()),
                due: t.due.clone(),
                scheduled: t.scheduled.clone(),
                time: t.time.clone(),
                priority: t.priority,
            })
            .collect()
    }

    fn all_tasks(&self) -> Vec<TaskItem> {
        let st = self.state.lock().unwrap();
        st.notes
            .iter()
            .flat_map(|(p, e)| self.task_items(&st, p, e))
            .collect()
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
                Pending::Toggle { path, line, raw } => client.toggle_task(path, *line, raw),
                Pending::Create { path, content } => {
                    self.create_remote(client, path, content).map(|_| ())
                }
            };
            match result {
                Err(e) if e.is_network() || matches!(e, CoreError::Unauthorized) => return Err(e),
                other => {
                    let mut st = self.state.lock().unwrap();
                    st.pending.remove(0);
                    let path = match &op {
                        Pending::Toggle { path, .. } | Pending::Create { path, .. } => path.clone(),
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
        let state = store.load_state();
        Ok(Arc::new(MindCrab {
            store,
            state: Mutex::new(state),
            sync_lock: Mutex::new(()),
        }))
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
        if !url.starts_with("http://") && !url.starts_with("https://") {
            url = format!("https://{url}");
        }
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
        let all = self.all_tasks();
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
            .all_tasks()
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
        let content = self.store.read_note(&path)?;
        let new =
            tasks::toggle(&content, line, &raw, &today).ok_or_else(|| CoreError::Conflict {
                msg: "the task changed meanwhile, sync and try again".into(),
            })?;
        {
            let mut st = self.state.lock().unwrap();
            let (title, mtime, size) = st
                .notes
                .get(&path)
                .map(|e| (e.title.clone(), e.mtime, e.size))
                .unwrap_or_else(|| (stem(&path).to_string(), -1, 0));
            self.store_note(&mut st, &path, &title, &new, mtime, size)?;
            st.pending.push(Pending::Toggle { path, line, raw });
            self.store.save_state(&st)?;
        }
        match self.flush_pending() {
            Ok(_) => Ok(self.state.lock().unwrap().pending.is_empty()),
            Err(e) if e.is_network() => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Saves shared text as a new note `Inbox/<title>.md`: on the server now if it can
    /// be reached, otherwise on the next sync.
    pub fn capture(&self, title: String, text: String) -> Result<CaptureResult, CoreError> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
