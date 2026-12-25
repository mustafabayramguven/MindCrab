//! IntCrab application wrapper extending `crab_core::App` with AI memory,
//! privacy rules (`.mcpignore`), activity logging, and semantic search.

use crate::embed::{Embedder, Waker};
use crate::memory::MemoryStoreExt;
use crate::vectors::{VectorsExt, write_chunks};
use anyhow::Result;
use crab_collab::CollabHook;
use crab_core::index::{self, IndexHook, Prepared};
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use crab_core::app::{AResult, AppError, Settings, WriteResult, ensure_token};

const RELATIVE_CUTOFF: f32 = 0.8;
const RELATED_CUTOFF: f32 = 0.5;

type Vectors = Arc<Vec<(String, i64, Vec<f32>)>>;
type VecCache = Option<(u64, Vectors)>;
type Fused = (String, (f32, Option<index::SearchHit>, Option<i64>));
type IgnoreCache = (
    Option<std::time::SystemTime>,
    Option<Arc<crate::scope::Ignore>>,
);

/// Unified `IndexHook` installed on `index.db` by IntCrab so memory, chunks, tasks,
/// activity, pending facts, connections, and collab tables stay atomic with note writes.
pub struct IntHook {
    pub memory_prefix: String,
    pub chunking: Arc<AtomicBool>,
    collab: CollabHook,
}

impl IntHook {
    pub fn new(memory_dir: &str, chunking: Arc<AtomicBool>) -> Self {
        Self {
            memory_prefix: format!("{}/", memory_dir.trim_matches('/')),
            chunking,
            collab: CollabHook,
        }
    }
}

impl IndexHook for IntHook {
    fn migrate(&self, conn: &Connection) -> Result<()> {
        crate::store::migrate_store(conn)?;
        crate::memory::migrate_memory_tables(conn)?;
        crate::vectors::migrate_vectors(conn)?;
        self.collab.migrate(conn)?;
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
        // Indexes from before the calendar (1.3 and older) lack the time and subtask columns.
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(tasks)")?
            .query_map([], |r| r.get(1))?
            .collect::<rusqlite::Result<_>>()?;
        for col in ["start_time", "end_time"] {
            if !cols.iter().any(|c| c == col) {
                conn.execute(&format!("ALTER TABLE tasks ADD COLUMN {col} TEXT"), [])?;
            }
        }
        if !cols.iter().any(|c| c == "parent") {
            conn.execute("ALTER TABLE tasks ADD COLUMN parent INTEGER", [])?;
        }
        Ok(())
    }

    fn on_upsert(&self, tx: &Transaction<'_>, p: &Prepared) -> Result<()> {
        tx.execute("DELETE FROM tasks WHERE path=?1", [&p.path])?;
        let tasks = crab_tasks::parse(&p.content);
        let mut ins = tx.prepare_cached(
            "INSERT INTO tasks(path,line,text,raw,done,due,scheduled,done_date,priority,start_time,end_time,parent)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        )?;
        for t in &tasks {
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
        if self.chunking.load(Ordering::Relaxed) {
            let chunks = crate::embed::chunk(&p.parsed.title, &p.parsed.body);
            write_chunks(tx, &p.path, &chunks)?;
        }
        crate::memory::sync_note(
            tx,
            &p.path,
            Some(&p.content),
            &self.memory_prefix,
            p.private,
        )?;
        Ok(())
    }

    fn on_remove(&self, tx: &Transaction<'_>, path: &str, private: bool) -> Result<()> {
        crate::memory::sync_note(tx, path, None, &self.memory_prefix, private)?;
        self.collab.on_remove(tx, path, private)
    }

    fn on_move(&self, tx: &Transaction<'_>, from: &str, p: &Prepared) -> Result<()> {
        tx.execute(
            "UPDATE chunks SET path=?2 WHERE path=?1",
            params![from, p.path],
        )?;
        crate::memory::sync_note(tx, from, None, &self.memory_prefix, p.private)?;
        Ok(())
    }

    fn on_rename(&self, tx: &Transaction<'_>, from: &str, to: &str) -> Result<()> {
        self.collab.on_rename(tx, from, to)
    }

    fn on_activity(
        &self,
        conn: &Connection,
        source: &str,
        kind: &str,
        path: &str,
        rev: Option<i64>,
        floor: i64,
        detail: Option<&str>,
    ) -> Result<()> {
        crate::store::record_activity(conn, source, kind, path, rev, floor, detail)
    }
}

pub struct App {
    pub core: Arc<crab_core::App>,
    pub chunking: Arc<AtomicBool>,
    pub embedder: Option<Embedder>,
    waker: Arc<Mutex<Waker>>,
    embed_error: Mutex<Option<String>>,
    vcache: Mutex<VecCache>,
    pub(crate) ignore_cache: Mutex<IgnoreCache>,
}

impl Deref for App {
    type Target = crab_core::App;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchOutcome {
    pub hits: Vec<index::SearchHit>,
    pub mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Related {
    pub path: String,
    pub title: String,
    pub score: f32,
    pub snippet: String,
}

impl App {
    pub fn core_arc(&self) -> Arc<crab_core::App> {
        self.core.clone()
    }

    pub fn open(
        vault_dir: &std::path::Path,
        data_dir: Option<PathBuf>,
        settings: Settings,
    ) -> Result<Self> {
        let chunking = Arc::new(AtomicBool::new(false));
        let hook = Arc::new(IntHook::new(&settings.memory_dir, chunking.clone()));
        let core = Arc::new(crab_core::App::open_with_db(
            vault_dir,
            data_dir,
            "index.db",
            settings.clone(),
            Some(hook),
        )?);
        core.idx().set_memory_dir(&settings.memory_dir)?;
        let waker = Arc::new(Mutex::new(Waker::none()));
        let waker_cb = waker.clone();
        core.set_on_change(Arc::new(move || {
            waker_cb.lock().unwrap_or_else(|p| p.into_inner()).wake();
        }));
        Ok(Self {
            core,
            chunking,
            embedder: None,
            waker,
            embed_error: Mutex::new(None),
            vcache: Mutex::new(None),
            ignore_cache: Mutex::new((None, None)),
        })
    }

    pub fn with_embedder(mut self, e: Option<Embedder>) -> Self {
        let on = e.is_some();
        self.chunking.store(on, Ordering::Relaxed);
        if !on && let Err(err) = self.idx().drop_pending_chunks() {
            tracing::warn!("dropping stale chunks: {err:#}");
        }
        self.embedder = e;
        self
    }

    pub fn set_waker(&self, w: Waker) {
        *self.waker.lock().unwrap_or_else(|p| p.into_inner()) = w;
    }

    pub fn set_embed_error(&self, e: Option<String>) {
        *self.embed_error.lock().unwrap_or_else(|p| p.into_inner()) = e;
    }

    pub fn semantic_enabled(&self) -> bool {
        self.embedder.is_some()
    }

    fn vectors(&self) -> Result<Vectors> {
        let idx = self.idx();
        let mut cache = self.vcache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((g, v)) = cache.as_ref()
            && *g == idx.data_gen
        {
            return Ok(v.clone());
        }
        let v = Arc::new(idx.load_vectors()?);
        *cache = Some((idx.data_gen, v.clone()));
        Ok(v)
    }

    fn nearest(
        &self,
        q: &[f32],
        exclude: Option<&str>,
        limit: usize,
        relative: f32,
        keep: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<(String, f32, i64)>> {
        let vecs = self.vectors()?;
        let mut best: HashMap<&str, (f32, i64)> = HashMap::new();
        for (p, i, v) in vecs.iter() {
            if Some(p.as_str()) == exclude || v.len() != q.len() || !keep(p) {
                continue;
            }
            let sc = crate::embed::dot(q, v);
            let e = best.entry(p.as_str()).or_insert((f32::MIN, *i));
            if sc > e.0 {
                *e = (sc, *i);
            }
        }
        let mut out: Vec<(String, f32, i64)> = best
            .into_iter()
            .map(|(p, (s, i))| (p.to_string(), s, i))
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        let floor = self
            .embedder
            .as_ref()
            .map(|e| e.cfg.min_score)
            .unwrap_or(0.0);
        if let Some(top) = out.first().map(|x| x.1) {
            let cut = floor.max(top * relative).max(f32::EPSILON);
            out.retain(|x| x.1 >= cut);
        }
        out.truncate(limit);
        Ok(out)
    }

    pub fn search(&self, query: &str, limit: usize, mode: &str) -> AResult<SearchOutcome> {
        let (text, tags, folder) = index::split_filters(query);
        let want_sem = self.embedder.is_some() && !text.is_empty() && mode != "keyword";
        let keyword = if mode == "semantic" && want_sem {
            Vec::new()
        } else {
            self.keyword_hits(query, limit.max(30), !tags.is_empty() && !text.is_empty())?
        };
        if !want_sem {
            let mut hits = keyword;
            hits.truncate(limit);
            return Ok(SearchOutcome {
                hits,
                mode: "keyword",
                warning: None,
            });
        }
        let qv = match self.embedder.as_ref().unwrap().embed_query(&text) {
            Ok(v) => v,
            Err(e) => {
                let mut hits = keyword;
                hits.truncate(limit);
                return Ok(SearchOutcome {
                    hits,
                    mode: "keyword",
                    warning: Some(format!("semantic search unavailable: {e:#}")),
                });
            }
        };
        let tagged = if tags.is_empty() {
            None
        } else {
            Some(self.idx().paths_with_tags(&tags)?)
        };
        let keep = |p: &str| {
            in_folder(p, folder.as_deref()) && tagged.as_ref().is_none_or(|s| s.contains(p))
        };
        let sem = self.nearest(&qv, None, limit.max(30), RELATIVE_CUTOFF, &keep)?;
        let idx = self.idx();

        const K: f32 = 60.0;
        let mut fused: HashMap<String, (f32, Option<index::SearchHit>, Option<i64>)> =
            HashMap::new();
        for (rank, h) in keyword.into_iter().enumerate() {
            let e = fused.entry(h.path.clone()).or_insert((0.0, None, None));
            e.0 += 1.0 / (K + rank as f32 + 1.0);
            e.1 = Some(h);
        }
        for (rank, (p, _score, ci)) in sem.into_iter().enumerate() {
            let e = fused.entry(p).or_insert((0.0, None, None));
            e.0 += 1.0 / (K + rank as f32 + 1.0);
            e.2 = Some(ci);
        }
        let mut ranked: Vec<Fused> = fused.into_iter().collect();
        ranked.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        let mut hits = Vec::new();
        for (path, (_, kw, ci)) in ranked {
            let hit = match kw {
                Some(h) => h,
                None => {
                    let Some((title, mtime, t)) = idx.title_mtime_tags(&path)? else {
                        continue;
                    };
                    let snippet = ci
                        .and_then(|i| idx.chunk_text(&path, i).ok().flatten())
                        .map(|c| short_snippet(&c))
                        .unwrap_or_default();
                    index::SearchHit {
                        path,
                        title,
                        snippet,
                        tags: t,
                        mtime,
                        semantic: true,
                    }
                }
            };
            hits.push(hit);
            if hits.len() >= limit {
                break;
            }
        }
        Ok(SearchOutcome {
            hits,
            mode: if mode == "semantic" {
                "semantic"
            } else {
                "hybrid"
            },
            warning: None,
        })
    }

    fn keyword_hits(
        &self,
        query: &str,
        want: usize,
        tag_filtered: bool,
    ) -> Result<Vec<index::SearchHit>> {
        let mut hits = Vec::new();
        for n in [want, want * 4, want * 16] {
            hits = self.idx().search(query, n)?;
            if !tag_filtered || hits.len() >= want {
                break;
            }
        }
        hits.truncate(want);
        Ok(hits)
    }

    pub fn related(&self, path: &str, limit: usize) -> AResult<Vec<Related>> {
        if self.embedder.is_none() {
            return Ok(Vec::new());
        }
        let vecs = self.vectors()?;
        let mine: Vec<&Vec<f32>> = vecs
            .iter()
            .filter(|(p, _, _)| p == path)
            .map(|(_, _, v)| v)
            .collect();
        if mine.is_empty() {
            return Ok(Vec::new());
        }
        let dim = mine[0].len();
        let mut centroid = vec![0f32; dim];
        for v in &mine {
            for (c, x) in centroid.iter_mut().zip(v.iter()) {
                *c += x;
            }
        }
        let centroid = crate::embed::normalize(centroid);
        let near = self.nearest(&centroid, Some(path), limit, RELATED_CUTOFF, &|_| true)?;
        let idx = self.idx();
        let mut out = Vec::new();
        for (p, score, ci) in near {
            if let Some((title, _, _)) = idx.title_mtime_tags(&p)? {
                let snippet = idx
                    .chunk_text(&p, ci)?
                    .map(|c| short_snippet(&c))
                    .unwrap_or_default();
                out.push(Related {
                    path: p,
                    title,
                    score,
                    snippet,
                });
            }
        }
        Ok(out)
    }

    pub fn embed_status(&self) -> Value {
        let (done, total) = self
            .ai_hidden_set()
            .and_then(|h| self.idx().embed_stats(&h))
            .unwrap_or((0, 0));
        let err = self
            .embed_error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        match &self.embedder {
            Some(e) => serde_json::json!({
                "enabled": true, "model": e.cfg.model, "done": done, "total": total, "error": err,
            }),
            None => serde_json::json!({"enabled": false, "done": 0, "total": total}),
        }
    }

    /// Re-runs `rechunk_missing` when semantic search is active after sync.
    pub fn full_sync(&self) -> Result<(usize, usize)> {
        let r = self.core.full_sync()?;
        if self.chunking.load(Ordering::Relaxed) {
            let _ = self.idx().rechunk_missing()?;
        }
        Ok(r)
    }

    /// Helper used by memory/mcp tests.
    #[cfg(test)]
    pub fn remember(
        &self,
        fact: &str,
        topic: Option<&str>,
        tags: &[String],
        source: &str,
    ) -> AResult<WriteResult> {
        let fact = fact.trim();
        if fact.is_empty() {
            return Err(AppError::BadRequest("fact must not be empty".into()));
        }
        let topic = topic
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("Inbox");
        let topic_clean: String = topic
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .collect();
        let path = format!(
            "{}/{}.md",
            self.settings.memory_dir,
            topic_clean.trim_start_matches('.')
        );
        let who = source.strip_prefix("mcp:").unwrap_or(source);
        let id = self.new_memory_id()?;
        let line = crate::memory::new_line(&id, fact, tags, who, "fact", None, None, None, None);
        let _w = self.wlock();
        let existed = self.vault.exists(&path);
        let content = if existed {
            self.vault.read(&path)?
        } else {
            format!("---\ntags: [memory]\n---\n# {topic}\n\n")
        };
        let new = crate::memory::insert_active(&content, &line);
        let hash = self.persist(&path, &new, source)?;
        Ok(WriteResult {
            path,
            hash,
            created: !existed,
        })
    }
}

fn short_snippet(chunk: &str) -> String {
    let s: String = chunk
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match s.char_indices().nth(180) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s,
    }
}

fn in_folder(p: &str, folder: Option<&str>) -> bool {
    let Some(f) = folder
        .map(|s| s.trim_matches('/'))
        .filter(|s| !s.is_empty())
    else {
        return true;
    };
    p.to_lowercase()
        .starts_with(&format!("{}/", f.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (tempfile::TempDir, App) {
        let d = tempfile::tempdir().unwrap();
        let a = App::open(d.path(), None, Settings::default()).unwrap();
        (d, a)
    }

    #[test]
    fn a_changed_memory_folder_is_indexed() {
        let d = tempfile::tempdir().unwrap();
        let open = |dir: &str| {
            let settings = Settings {
                memory_dir: dir.into(),
                ..Default::default()
            };
            App::open(d.path(), None, settings).unwrap()
        };
        let a = open("Memory");
        a.write_note("Hafıza/T.md", "# T\n\n- kahve sever\n", None, "t")
            .unwrap();
        assert!(a.idx().memory_rows().unwrap().is_empty());
        drop(a);
        assert_eq!(open("Hafıza").idx().memory_rows().unwrap().len(), 1);
    }

    #[test]
    fn hidden_notes_are_never_sent_to_the_embedder() {
        let d = tempfile::tempdir().unwrap();
        let a = App::open(d.path(), None, Settings::default()).unwrap();
        a.chunking.store(true, Ordering::Relaxed);
        a.write_note("Açık.md", "bir", None, "t").unwrap();
        a.write_note("Gizli.md", "---\nai: false\n---\niki", None, "t")
            .unwrap();
        a.write_note("Özel/x.md", "üç", None, "t").unwrap();
        a.set_ai_ignore("Özel/\n").unwrap();
        let hidden = a.ai_hidden_set().unwrap();
        let sent = a.idx().pending_chunks(100, &hidden).unwrap();
        assert!(!sent.is_empty() && sent.iter().all(|c| c.0 == "Açık.md"));
        assert_eq!(a.idx().embed_stats(&hidden).unwrap().1, sent.len() as i64);
    }

    #[test]
    fn chunk_vectors_follow_their_text() {
        let (_d, a) = app();
        a.chunking.store(true, Ordering::Relaxed);
        let mut i = a.idx();
        let section = |n: usize| {
            let sentence = format!("Section {n} text. ");
            format!("## S{n}\n\n{}", sentence.repeat(30))
        };
        let body = (0..4).map(section).collect::<Vec<_>>().join("\n\n");
        i.upsert("a.md", &body, 1, 1, "t").unwrap();
        // Fake vectors: [index at embedding time].
        let rows: Vec<_> = i
            .pending_chunks(100, &Default::default())
            .unwrap()
            .into_iter()
            .map(|(p, n, h, _)| (p, n, h, vec![n as f32]))
            .collect();
        assert_eq!(rows.len(), 4);
        i.store_vectors(&rows).unwrap();
        assert_eq!(
            i.rechunk_missing().unwrap(),
            1,
            "first run checks every note"
        );
        assert_eq!(i.rechunk_missing().unwrap(), 0);
        assert_eq!(
            i.load_vectors().unwrap().len(),
            4,
            "re-chunking keeps vectors"
        );

        // A new section at the top shifts every chunk down; their vectors move along.
        let shifted = format!("## New\n\nFresh text.\n\n{body}");
        i.upsert("a.md", &shifted, 1, 2, "t").unwrap();
        let pending = i.pending_chunks(100, &Default::default()).unwrap();
        assert_eq!(pending.len(), 1, "only the new chunk needs a vector");
        assert_eq!(pending[0].1, 0);
        let vecs = i.load_vectors().unwrap();
        assert_eq!(vecs.len(), 4);
        assert!(vecs.iter().all(|(_, n, v)| *v == vec![(*n - 1) as f32]));

        // A chunk the API rejects is skipped: not pending, not searched — until it changes.
        let p = &pending[0];
        i.store_vectors(&[(p.0.clone(), p.1, p.2.clone(), Vec::new())])
            .unwrap();
        assert!(
            i.pending_chunks(100, &Default::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(i.load_vectors().unwrap().len(), 4);
        assert_eq!(i.embed_stats(&Default::default()).unwrap(), (5, 5));
        let edited = shifted.replace("Fresh text.", "Fresher text.");
        i.upsert("a.md", &edited, 1, 3, "t").unwrap();
        assert_eq!(i.pending_chunks(100, &Default::default()).unwrap().len(), 1);

        // Without an embedder only the waiting chunk goes; embedded ones stay.
        assert_eq!(i.drop_pending_chunks().unwrap(), 1);
        assert_eq!(i.embed_stats(&Default::default()).unwrap(), (4, 4));
        // Edited while semantic search is off: chunks aren't updated…
        a.chunking.store(false, Ordering::Relaxed);
        let edited = edited.replace("Section 3 text.", "Section three.");
        i.upsert("a.md", &edited, 1, 4, "t").unwrap();
        assert_eq!(i.embed_stats(&Default::default()).unwrap(), (4, 4));
        // …so turning it back on re-chunks every note, keeping what still matches.
        a.chunking.store(true, Ordering::Relaxed);
        assert_eq!(i.rechunk_missing().unwrap(), 1);
        let pending: Vec<i64> = i
            .pending_chunks(100, &Default::default())
            .unwrap()
            .into_iter()
            .map(|p| p.1)
            .collect();
        assert_eq!(pending, vec![0, 4]);
        assert_eq!(i.load_vectors().unwrap().len(), 3);
        assert_eq!(i.rechunk_missing().unwrap(), 0);
    }

    #[test]
    fn memory_cleanup() {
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
    }

    #[test]
    fn old_task_tables_get_calendar_columns() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join(".mindcrab");
        std::fs::create_dir_all(&data).unwrap();
        {
            let c = Connection::open(data.join("index.db")).unwrap();
            c.execute_batch(
                "CREATE TABLE tasks(path TEXT NOT NULL, line INTEGER NOT NULL, text TEXT NOT NULL,
                    raw TEXT NOT NULL, done INTEGER NOT NULL, due TEXT, scheduled TEXT,
                    done_date TEXT, priority INTEGER NOT NULL);",
            )
            .unwrap();
        }
        let a = App::open(d.path(), None, Settings::default()).unwrap();
        let cols: Vec<String> = a
            .idx()
            .conn
            .prepare("PRAGMA table_info(tasks)")
            .unwrap()
            .query_map([], |r| r.get(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for c in ["start_time", "end_time", "parent"] {
            assert!(cols.iter().any(|x| x == c), "{c}");
        }
    }

    #[test]
    fn remember_and_daily() {
        let (_d, a) = app();
        let r = a
            .remember(
                "Kahveyi şekersiz içer",
                Some("Tercihler"),
                &["yemek".into()],
                "mcp:claude",
            )
            .unwrap();
        assert_eq!(r.path, "Memory/Tercihler.md");
        let c = a.read_note(&r.path).unwrap().content;
        assert!(c.contains("- Kahveyi şekersiz içer #yemek — _"), "{c}");
        assert!(c.contains(", claude_"));
        assert_eq!(a.idx().search("sekersiz", 5).unwrap().len(), 1);
        let d = a.ensure_daily(Some("2026-01-02"), "t").unwrap();
        assert_eq!(d, "Journal/2026-01-02.md");
        assert!(a.ensure_daily(Some("2026-13-02"), "t").is_err());
    }

    #[test]
    fn rename_keeps_vectors() {
        let (_d, a) = app();
        a.chunking.store(true, Ordering::Relaxed);
        a.write_note("Old.md", "# Başlık\n\nsome text\n\nmore text", None, "t")
            .unwrap();
        let rows: Vec<_> = a
            .idx()
            .pending_chunks(100, &Default::default())
            .unwrap()
            .into_iter()
            .map(|(p, i, h, _)| (p, i, h, vec![1.0f32, 0.0]))
            .collect();
        assert!(!rows.is_empty());
        a.idx().store_vectors(&rows).unwrap();
        a.rename_note("Old.md", "dir/New.md", "t").unwrap();
        let n = rows.len() as i64;
        assert_eq!(a.idx().embed_stats(&Default::default()).unwrap(), (n, n));
        assert!(
            a.idx()
                .load_vectors()
                .unwrap()
                .iter()
                .all(|(p, _, _)| p == "dir/New.md")
        );
        assert!(a.idx().title_mtime_tags("Old.md").unwrap().is_none());
        assert_eq!(
            a.idx().title_mtime_tags("dir/New.md").unwrap().unwrap().0,
            "Başlık"
        );
        assert_eq!(a.idx().search("some", 5).unwrap()[0].path, "dir/New.md");
        assert_eq!(a.idx().revisions("dir/New.md").unwrap().len(), 0);
    }

    #[test]
    fn semantic_filters_apply_before_the_cut() {
        let (_d, a) = app();
        a.chunking.store(true, Ordering::Relaxed);
        a.write_note("A/x.md", "alpha", None, "t").unwrap();
        a.write_note("b/y.md", "beta #rare", None, "t").unwrap();
        a.write_note("c/z.md", "gamma #rare/sub", None, "t")
            .unwrap();
        let rows: Vec<_> = a
            .idx()
            .pending_chunks(100, &Default::default())
            .unwrap()
            .into_iter()
            .map(|(p, i, h, _)| {
                let v = if p == "A/x.md" {
                    vec![1.0f32, 0.0]
                } else {
                    vec![0.6, 0.8]
                };
                (p, i, h, v)
            })
            .collect();
        a.idx().store_vectors(&rows).unwrap();
        let q = [1.0f32, 0.0];
        assert_eq!(
            a.nearest(&q, None, 1, 0.0, &|_| true).unwrap()[0].0,
            "A/x.md"
        );
        // The best hit overall is outside the folder; the filter must not leave nothing.
        let in_b = a
            .nearest(&q, None, 1, RELATIVE_CUTOFF, &|p| in_folder(p, Some("B")))
            .unwrap();
        assert_eq!(in_b.len(), 1);
        assert_eq!(in_b[0].0, "b/y.md");

        let tagged = |t: &[&str]| {
            let tags: Vec<String> = t.iter().map(|s| s.to_string()).collect();
            let mut v: Vec<String> = a
                .idx()
                .paths_with_tags(&tags)
                .unwrap()
                .into_iter()
                .collect();
            v.sort();
            v
        };
        assert_eq!(tagged(&["rare"]), ["b/y.md", "c/z.md"]);
        assert_eq!(tagged(&["rare/sub"]), ["c/z.md"]);
        assert!(tagged(&["rar"]).is_empty());

        assert!(in_folder("Notes/a.md", Some("notes")));
        assert!(!in_folder("Notesx/a.md", Some("Notes")));
        assert!(!in_folder("Notes", Some("Notes")));
        assert!(in_folder("x.md", None) && in_folder("x.md", Some("")));
    }
}
