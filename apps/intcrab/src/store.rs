//! Extra index tables: AI activity log, pending (unreviewed) facts, MCP
//! connections and the task list.

use crate::scope::{Profile, Scope};
use anyhow::Result;
use crab_core::index::{Index, Revision, now_ms};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

const MAX_ACTIVITY: i64 = 5000;

/// `last_used` of a connection is written at most this often (every MCP call
/// would otherwise be a database write).
const LAST_USED_EVERY_MS: i64 = 60_000;

#[derive(Debug, Clone, Serialize)]
pub struct Activity {
    pub id: i64,
    pub ts: i64,
    pub source: String,
    /// create | update | delete | move
    pub kind: String,
    pub path: String,
    /// Revision holding the content *before* this change (update/delete).
    pub rev: Option<i64>,
    /// Revisions table high-water mark right after the change.
    #[serde(skip)]
    pub floor: i64,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingFact {
    pub id: i64,
    pub ts: i64,
    pub source: String,
    pub topic: Option<String>,
    pub fact: String,
    pub tags: Vec<String>,
    /// Memory metadata (kind, key, project, why it waits: review / conflict / inference).
    pub meta: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub id: i64,
    pub name: String,
    pub token_hint: String,
    pub read_only: bool,
    /// Sees the hidden notes of its folders (see [`Scope::hidden`]).
    pub hidden: bool,
    pub review: bool,
    /// The AI may save important facts on its own (not only when asked).
    pub auto_capture: bool,
    /// Memory automation profile (`review` and `auto_capture` follow from it).
    pub profile: Profile,
    pub folders: Vec<String>,
    pub created: i64,
    pub last_used: Option<i64>,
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
    /// Start time `HH:MM`.
    pub time: Option<String>,
    /// End time `HH:MM`.
    pub end: Option<String>,
    /// Line of the parent task in the same note (subtasks).
    pub parent: Option<i64>,
    /// The task's day: due, else scheduled, else the parent's day, else the date of
    /// the daily note it is in (filled in by `App::tasks`).
    pub date: Option<String>,
}

/// (path, title, frontmatter json, mtime, private)
#[allow(dead_code)]
pub type NoteRow = (String, String, String, i64, bool);

pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn migrate_store(conn: &rusqlite::Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS activity(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            source TEXT NOT NULL,
            kind TEXT NOT NULL,
            path TEXT NOT NULL,
            rev INTEGER,
            floor INTEGER NOT NULL,
            detail TEXT
        );
        CREATE TABLE IF NOT EXISTS pending_facts(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            source TEXT NOT NULL,
            topic TEXT,
            fact TEXT NOT NULL,
            tags TEXT NOT NULL,
            meta TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS connections(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            token_hint TEXT NOT NULL,
            read_only INTEGER NOT NULL,
            review INTEGER NOT NULL,
            auto_capture INTEGER NOT NULL DEFAULT 0,
            profile TEXT,
            hidden INTEGER NOT NULL DEFAULT 0,
            folders TEXT NOT NULL,
            created INTEGER NOT NULL,
            last_used INTEGER
        );
        CREATE INDEX IF NOT EXISTS activity_path ON activity(path, id);",
    )?;
    let has_col = |table: &str, col: &str| -> Result<bool> {
        let mut st = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let cols = st
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(cols.iter().any(|c| c == col))
    };
    if !has_col("pending_facts", "meta")? {
        conn.execute(
            "ALTER TABLE pending_facts ADD COLUMN meta TEXT NOT NULL DEFAULT '{}'",
            [],
        )?;
    }
    if !has_col("connections", "auto_capture")? {
        conn.execute(
            "ALTER TABLE connections ADD COLUMN auto_capture INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    if !has_col("connections", "profile")? {
        conn.execute("ALTER TABLE connections ADD COLUMN profile TEXT", [])?;
    }
    if !has_col("connections", "hidden")? {
        conn.execute(
            "ALTER TABLE connections ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

pub fn record_activity(
    conn: &rusqlite::Connection,
    source: &str,
    kind: &str,
    path: &str,
    rev: Option<i64>,
    floor: i64,
    detail: Option<&str>,
) -> Result<()> {
    let last: Option<(i64, String, String, String, i64)> = conn
        .query_row(
            "SELECT id, source, kind, path, ts FROM activity ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let now = now_ms();
    if kind == "update"
        && source == "web"
        && let Some((id, ls, lk, lp, lt)) = last
        && ls == source
        && lk == kind
        && lp == path
        && now - lt < crab_core::index::COALESCE_MS
    {
        conn.execute(
            "UPDATE activity SET ts=?2, floor=?3 WHERE id=?1",
            params![id, now, floor],
        )?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO activity(ts, source, kind, path, rev, floor, detail) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![now, source, kind, path, rev, floor, detail],
    )?;
    conn.execute(
        "DELETE FROM activity WHERE id <= (SELECT MAX(id) - ?1 FROM activity)",
        [MAX_ACTIVITY],
    )?;
    Ok(())
}

pub trait StoreExt {
    #[allow(dead_code)]
    fn max_rev(&self) -> Result<i64>;
    fn ai_revisions(&self, path: &str, limit: usize) -> Result<Vec<Revision>>;
    fn ai_revision(&self, id: i64) -> Result<Option<(String, String)>>;
    fn activity(&self, ai_only: bool, before: Option<i64>, limit: usize) -> Result<Vec<Activity>>;
    fn activity_get(&self, id: i64) -> Result<Option<Activity>>;
    #[cfg(test)]
    fn add_pending(
        &self,
        source: &str,
        topic: Option<&str>,
        fact: &str,
        tags: &[String],
    ) -> Result<i64>;
    fn add_pending_meta(
        &self,
        source: &str,
        topic: Option<&str>,
        fact: &str,
        tags: &[String],
        meta: &serde_json::Value,
    ) -> Result<i64>;
    fn pending(&self) -> Result<Vec<PendingFact>>;
    fn take_pending(&self, id: i64) -> Result<Option<PendingFact>>;
    fn pending_count(&self) -> Result<i64>;
    fn add_connection(
        &self,
        name: &str,
        token: &str,
        read_only: bool,
        hidden: bool,
        profile: Profile,
        folders: &[String],
    ) -> Result<i64>;
    fn update_connection(
        &self,
        id: i64,
        name: &str,
        read_only: bool,
        hidden: bool,
        profile: Profile,
        folders: &[String],
    ) -> Result<bool>;
    fn delete_connection(&self, id: i64) -> Result<bool>;
    fn connections(&self) -> Result<Vec<Connection>>;
    fn connection_scope(&self, token: &str) -> Result<Option<Scope>>;
    #[allow(dead_code)]
    fn count_due_tasks(&self, day: &str) -> Result<i64>;
    fn tasks(&self, include_done: bool) -> Result<Vec<TaskRow>>;
}

fn row_activity(r: &rusqlite::Row) -> rusqlite::Result<Activity> {
    Ok(Activity {
        id: r.get(0)?,
        ts: r.get(1)?,
        source: r.get(2)?,
        kind: r.get(3)?,
        path: r.get(4)?,
        rev: r.get(5)?,
        floor: r.get(6)?,
        detail: r.get(7)?,
    })
}

fn row_pending(r: &rusqlite::Row) -> rusqlite::Result<PendingFact> {
    let tags: String = r.get(5)?;
    let meta: String = r.get(6)?;
    Ok(PendingFact {
        id: r.get(0)?,
        ts: r.get(1)?,
        source: r.get(2)?,
        topic: r.get(3)?,
        fact: r.get(4)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        meta: serde_json::from_str(&meta).unwrap_or_else(|_| serde_json::json!({})),
    })
}

fn row_conn(r: &rusqlite::Row) -> rusqlite::Result<Connection> {
    let folders: String = r.get(6)?;
    let profile = r
        .get::<_, Option<String>>(10)?
        .as_deref()
        .and_then(Profile::parse)
        .unwrap_or_else(|| {
            Profile::from_flags(r.get(4).unwrap_or(false), r.get(9).unwrap_or(false))
        });
    Ok(Connection {
        id: r.get(0)?,
        name: r.get(1)?,
        token_hint: r.get(2)?,
        read_only: r.get(3)?,
        hidden: r.get(11)?,
        review: profile == Profile::Review,
        auto_capture: profile.captures(),
        profile,
        folders: serde_json::from_str(&folders).unwrap_or_default(),
        created: r.get(7)?,
        last_used: r.get(8)?,
    })
}

impl StoreExt for Index {
    /// Indexes for the tables used here: activity coalescing looks up the last
    /// entry of a path, the due-task badge counts open tasks by date.
    /// Idempotent; called at the end of [`Index::open`].
    fn max_rev(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(id),0) FROM revisions", [], |r| {
                r.get(0)
            })?)
    }

    // ------------------------------------------------------------ history seen by AI clients

    /// Revisions of `path` an AI client may see, newest first (at most `limit`).
    /// The walk stops at the newest revision whose own text hides it from AI
    /// (`ai: false` …): that one and everything older stay hidden, because the
    /// note was made private after they were written. This keeps the history of
    /// a private note hidden even after the note itself was deleted.
    fn ai_revisions(&self, path: &str, limit: usize) -> Result<Vec<Revision>> {
        let mut st = self.conn.prepare(
            "SELECT id, path, hash, created_at, source, length(content), content FROM revisions WHERE path=?1 ORDER BY id DESC",
        )?;
        let mut rows = st.query([path])?;
        let mut out = Vec::new();
        while out.len() < limit {
            let Some(r) = rows.next()? else { break };
            if crab_core::note::content_private(&r.get::<_, String>(6)?) {
                break;
            }
            out.push(Revision {
                id: r.get(0)?,
                path: r.get(1)?,
                hash: r.get(2)?,
                created_at: r.get(3)?,
                source: r.get(4)?,
                size: r.get(5)?,
            });
        }
        Ok(out)
    }

    /// `(path, content)` of revision `id` when an AI client may see it: neither
    /// it nor any later revision of the same note is private (see [`Self::ai_revisions`]).
    fn ai_revision(&self, id: i64) -> Result<Option<(String, String)>> {
        let Some((path, content)) = self.revision(id)? else {
            return Ok(None);
        };
        if crab_core::note::content_private(&content) {
            return Ok(None);
        }
        let mut st = self
            .conn
            .prepare("SELECT content FROM revisions WHERE path=?1 AND id > ?2 ORDER BY id DESC")?;
        let mut rows = st.query(params![path, id])?;
        while let Some(r) = rows.next()? {
            if crab_core::note::content_private(&r.get::<_, String>(0)?) {
                return Ok(None);
            }
        }
        Ok(Some((path, content)))
    }

    // ------------------------------------------------------------ activity

    /// Newest first. `ai_only` keeps changes made over MCP.
    fn activity(&self, ai_only: bool, before: Option<i64>, limit: usize) -> Result<Vec<Activity>> {
        let mut st = self.conn.prepare(
            "SELECT id,ts,source,kind,path,rev,floor,detail FROM activity
             WHERE (?1 = 0 OR source LIKE 'mcp:%') AND (?2 IS NULL OR id < ?2)
             ORDER BY id DESC LIMIT ?3",
        )?;
        Ok(st
            .query_map(params![ai_only as i64, before, limit as i64], row_activity)?
            .collect::<Result<_, _>>()?)
    }

    fn activity_get(&self, id: i64) -> Result<Option<Activity>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id,ts,source,kind,path,rev,floor,detail FROM activity WHERE id=?1",
                [id],
                row_activity,
            )
            .optional()?)
    }

    // ------------------------------------------------------------ pending facts

    #[cfg(test)]
    fn add_pending(
        &self,
        source: &str,
        topic: Option<&str>,
        fact: &str,
        tags: &[String],
    ) -> Result<i64> {
        self.add_pending_meta(source, topic, fact, tags, &serde_json::json!({}))
    }

    fn add_pending_meta(
        &self,
        source: &str,
        topic: Option<&str>,
        fact: &str,
        tags: &[String],
        meta: &serde_json::Value,
    ) -> Result<i64> {
        // Null fields are left out so the stored JSON stays small.
        let meta = match meta {
            serde_json::Value::Object(m) => serde_json::Value::Object(
                m.iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            ),
            v => v.clone(),
        };
        self.conn.execute(
            "INSERT INTO pending_facts(ts,source,topic,fact,tags,meta) VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                now_ms(),
                source,
                topic,
                fact,
                serde_json::to_string(tags)?,
                meta.to_string()
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn pending(&self) -> Result<Vec<PendingFact>> {
        let mut st = self
            .conn
            .prepare("SELECT id,ts,source,topic,fact,tags,meta FROM pending_facts ORDER BY id")?;
        Ok(st.query_map([], row_pending)?.collect::<Result<_, _>>()?)
    }

    fn take_pending(&self, id: i64) -> Result<Option<PendingFact>> {
        let f = self
            .conn
            .query_row(
                "SELECT id,ts,source,topic,fact,tags,meta FROM pending_facts WHERE id=?1",
                [id],
                row_pending,
            )
            .optional()?;
        if f.is_some() {
            self.conn
                .execute("DELETE FROM pending_facts WHERE id=?1", [id])?;
        }
        Ok(f)
    }

    fn pending_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM pending_facts", [], |r| r.get(0))?)
    }

    // ------------------------------------------------------------ connections

    fn add_connection(
        &self,
        name: &str,
        token: &str,
        read_only: bool,
        hidden: bool,
        profile: Profile,
        folders: &[String],
    ) -> Result<i64> {
        let hint = format!("…{}", &token[token.len().saturating_sub(4)..]);
        // The two switches are kept in step for older versions after a downgrade.
        self.conn.execute(
            "INSERT INTO connections(name,token_hash,token_hint,read_only,review,folders,created,auto_capture,profile,hidden) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![name, token_hash(token), hint, read_only, profile == Profile::Review, serde_json::to_string(folders)?, now_ms(), profile.captures(), profile.as_str(), hidden],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn update_connection(
        &self,
        id: i64,
        name: &str,
        read_only: bool,
        hidden: bool,
        profile: Profile,
        folders: &[String],
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connections SET name=?2, read_only=?3, review=?4, folders=?5, auto_capture=?6, profile=?7, hidden=?8 WHERE id=?1",
            params![id, name, read_only, profile == Profile::Review, serde_json::to_string(folders)?, profile.captures(), profile.as_str(), hidden],
        )? > 0)
    }

    fn delete_connection(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM connections WHERE id=?1", [id])?
            > 0)
    }

    fn connections(&self) -> Result<Vec<Connection>> {
        let mut st = self.conn.prepare(
            "SELECT id,name,token_hint,read_only,review,token_hash,folders,created,last_used,auto_capture,profile,hidden FROM connections ORDER BY id",
        )?;
        Ok(st.query_map([], row_conn)?.collect::<Result<_, _>>()?)
    }

    /// Looks up a connection by its token and records the use (at most once a
    /// minute, so read-only calls don't each write to the database).
    fn connection_scope(&self, token: &str) -> Result<Option<Scope>> {
        let c = self
            .conn
            .query_row(
                "SELECT id,name,token_hint,read_only,review,token_hash,folders,created,last_used,auto_capture,profile,hidden FROM connections WHERE token_hash=?1",
                [token_hash(token)],
                row_conn,
            )
            .optional()?;
        if let Some(c) = &c {
            let now = now_ms();
            // Also rewrite it when the clock went backwards.
            if c.last_used
                .is_none_or(|t| !(0..LAST_USED_EVERY_MS).contains(&(now - t)))
            {
                self.conn.execute(
                    "UPDATE connections SET last_used=?2 WHERE id=?1",
                    params![c.id, now],
                )?;
            }
        }
        Ok(c.map(|c| {
            Scope {
                name: c.name,
                read_only: c.read_only,
                hidden: c.hidden,
                review: c.review,
                auto_capture: c.auto_capture,
                profile: c.profile,
                folders: c.folders,
            }
            .with_profile(c.profile)
        }))
    }

    // ------------------------------------------------------------ tasks

    fn count_due_tasks(&self, day: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE done = 0 AND COALESCE(due, scheduled) <= ?1",
            [day],
            |r| r.get(0),
        )?)
    }

    fn tasks(&self, include_done: bool) -> Result<Vec<TaskRow>> {
        let mut st = self.conn.prepare(
            "SELECT t.path, n.title, t.line, t.text, t.raw, t.done, t.due, t.scheduled, t.done_date, t.priority, n.private,
                    t.start_time, t.end_time, t.parent
             FROM tasks t JOIN notes n ON n.path = t.path
             WHERE (?1 = 1 OR t.done = 0)
             ORDER BY t.done, COALESCE(t.due, t.scheduled, '9999') , t.priority DESC, t.path, t.line",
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crab_core::index::Index;

    #[test]
    fn connections_and_pending() {
        let d = tempfile::tempdir().unwrap();
        let i = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(crate::app::IntHook::new(
                "Memory",
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))),
        )
        .unwrap();
        let id = i
            .add_connection(
                "gemini",
                "mc_secret_token_1234",
                true,
                false,
                Profile::Review,
                &["Projeler".into()],
            )
            .unwrap();
        let s = i.connection_scope("mc_secret_token_1234").unwrap().unwrap();
        assert_eq!(s.name, "gemini");
        assert!(s.read_only && s.review && !s.auto_capture);
        assert_eq!(s.profile, Profile::Review);
        assert!(i.connection_scope("wrong").unwrap().is_none());
        assert!(i.connections().unwrap()[0].last_used.is_some());
        assert_eq!(i.connections().unwrap()[0].token_hint, "…1234");
        assert!(i.delete_connection(id).unwrap());

        let pid = i
            .add_pending("mcp:x", Some("Konu"), "bir bilgi", &["a".into()])
            .unwrap();
        assert_eq!(i.pending_count().unwrap(), 1);
        assert_eq!(i.take_pending(pid).unwrap().unwrap().fact, "bir bilgi");
        assert_eq!(i.pending_count().unwrap(), 0);
    }

    #[test]
    fn take_pending_by_id() {
        let d = tempfile::tempdir().unwrap();
        let i = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(crate::app::IntHook::new(
                "Memory",
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))),
        )
        .unwrap();
        let a = i.add_pending("mcp:x", None, "bir", &[]).unwrap();
        let b = i
            .add_pending("mcp:x", Some("T"), "iki", &["t".into()])
            .unwrap();
        assert!(i.take_pending(b + 100).unwrap().is_none());
        assert_eq!(i.pending_count().unwrap(), 2);
        let f = i.take_pending(b).unwrap().unwrap();
        assert_eq!(
            (f.fact.as_str(), f.topic.as_deref(), f.tags),
            ("iki", Some("T"), vec!["t".to_string()])
        );
        assert!(i.take_pending(b).unwrap().is_none());
        assert_eq!(i.pending().unwrap()[0].id, a);
    }

    #[test]
    fn last_used_is_throttled() {
        let d = tempfile::tempdir().unwrap();
        let i = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(crate::app::IntHook::new(
                "Memory",
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))),
        )
        .unwrap();
        let id = i
            .add_connection("c", "mcc_token_abcd", false, false, Profile::Manual, &[])
            .unwrap();
        let last = |i: &Index| i.connections().unwrap()[0].last_used;
        assert!(last(&i).is_none());
        i.connection_scope("mcc_token_abcd").unwrap().unwrap();
        let first = last(&i).unwrap();
        // A recent value is left alone…
        i.conn
            .execute(
                "UPDATE connections SET last_used=?2 WHERE id=?1",
                params![id, first - 1000],
            )
            .unwrap();
        i.connection_scope("mcc_token_abcd").unwrap().unwrap();
        assert_eq!(last(&i), Some(first - 1000));
        // …an old one (or one in the future) is refreshed.
        for stale in [first - LAST_USED_EVERY_MS - 1, first + 3_600_000] {
            i.conn
                .execute(
                    "UPDATE connections SET last_used=?2 WHERE id=?1",
                    params![id, stale],
                )
                .unwrap();
            i.connection_scope("mcc_token_abcd").unwrap().unwrap();
            let now = last(&i).unwrap();
            assert!(now >= first && now < first + 3_600_000, "{stale} → {now}");
        }
    }

    #[test]
    fn store_indexes_exist() {
        let d = tempfile::tempdir().unwrap();
        let i = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(crate::app::IntHook::new(
                "Memory",
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))),
        )
        .unwrap();
        for name in ["activity_path", "tasks_due"] {
            let n: i64 = i
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?1",
                    [name],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{name}");
        }
    }

    #[test]
    fn ai_revisions_stop_at_private_versions() {
        let d = tempfile::tempdir().unwrap();
        let i = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(crate::app::IntHook::new(
                "Memory",
                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ))),
        )
        .unwrap();
        let add = |path: &str, content: &str| -> i64 {
            i.conn
                .execute(
                    "INSERT INTO revisions(path, content, hash, created_at, source) VALUES(?1,?2,'h',0,'t')",
                    params![path, content],
                )
                .unwrap();
            i.conn.last_insert_rowid()
        };
        let old = add("N.md", "açık ilk sürüm");
        let private = add("N.md", "---\nai: false # gizli\n---\nsır");
        let newer = add("N.md", "yeniden açık");
        let other = add("Başka.md", "başka not");
        let ids = |p: &str| -> Vec<i64> {
            i.ai_revisions(p, 50)
                .unwrap()
                .into_iter()
                .map(|r| r.id)
                .collect()
        };
        assert_eq!(ids("N.md"), vec![newer]);
        assert_eq!(ids("Başka.md"), vec![other]);
        assert!(i.ai_revisions("N.md", 0).unwrap().is_empty());
        assert!(i.ai_revision(old).unwrap().is_none());
        assert!(i.ai_revision(private).unwrap().is_none());
        assert_eq!(i.ai_revision(newer).unwrap().unwrap().1, "yeniden açık");
        assert!(i.ai_revision(other).unwrap().is_some());
        assert!(i.ai_revision(9999).unwrap().is_none());
        // The usual listing still shows everything to the user.
        assert_eq!(i.revisions("N.md").unwrap().len(), 3);
    }
}
