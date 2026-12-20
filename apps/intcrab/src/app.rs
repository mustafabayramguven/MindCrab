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
        Ok(())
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
        let (done, total) = self.idx().embed_stats().unwrap_or((0, 0));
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
