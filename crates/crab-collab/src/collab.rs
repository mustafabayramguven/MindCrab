//! Tables for the Docs-style features: comment threads, suggested edits and
//! read-only share links. Unlike the rest of the index they can't be rebuilt
//! from the files, so they are migrated, never dropped.

use anyhow::Result;
use crab_core::index::{Index, IndexHook, now_ms};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;

/// Bump with a new step in [`Index::migrate`].
const SCHEMA: i64 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct Comment {
    pub id: i64,
    pub path: String,
    /// Thread root for replies, `None` on the first comment of a thread.
    pub parent: Option<i64>,
    /// The words the thread is about (empty: the whole note).
    pub quote: String,
    pub prefix: String,
    pub suffix: String,
    pub body: String,
    pub author: String,
    pub ts: i64,
    pub edited: Option<i64>,
    pub resolved: Option<i64>,
    pub resolved_by: Option<String>,
    /// emoji -> authors
    pub reactions: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub id: i64,
    pub path: String,
    pub ts: i64,
    pub author: String,
    pub old: String,
    pub new: String,
    pub reason: String,
    /// pending | accepted | rejected | stale
    pub status: String,
    pub decided: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Share {
    pub token: String,
    pub path: String,
    pub created: i64,
    pub expires: Option<i64>,
    pub views: i64,
}

fn comment_row(r: &Row) -> rusqlite::Result<Comment> {
    Ok(Comment {
        id: r.get(0)?,
        path: r.get(1)?,
        parent: r.get(2)?,
        quote: r.get(3)?,
        prefix: r.get(4)?,
        suffix: r.get(5)?,
        body: r.get(6)?,
        author: r.get(7)?,
        ts: r.get(8)?,
        edited: r.get(9)?,
        resolved: r.get(10)?,
        resolved_by: r.get(11)?,
        reactions: Vec::new(),
    })
}

const COMMENT_COLS: &str =
    "id,path,parent,quote,prefix,suffix,body,author,ts,edited,resolved,resolved_by";

fn suggestion_row(r: &Row) -> rusqlite::Result<Suggestion> {
    Ok(Suggestion {
        id: r.get(0)?,
        path: r.get(1)?,
        ts: r.get(2)?,
        author: r.get(3)?,
        old: r.get(4)?,
        new: r.get(5)?,
        reason: r.get(6)?,
        status: r.get(7)?,
        decided: r.get(8)?,
    })
}

/// Extension hook that creates/migrates collab tables and keeps them following note renames.
pub struct CollabHook;

impl IndexHook for CollabHook {
    fn migrate(&self, conn: &rusqlite::Connection) -> Result<()> {
        migrate_collab(conn)
    }

    /// A deleted note's share links die with it, or a later note at the same path would be
    /// public from the start. Comments and suggestions stay, for when the note is restored.
    fn on_remove(&self, tx: &rusqlite::Transaction<'_>, path: &str, _private: bool) -> Result<()> {
        tx.execute("DELETE FROM shares WHERE path=?1", [path])?;
        Ok(())
    }

    fn on_rename(&self, tx: &rusqlite::Transaction<'_>, from: &str, to: &str) -> Result<()> {
        for table in ["comments", "suggestions", "shares"] {
            tx.execute(
                &format!("UPDATE {table} SET path=?2 WHERE path=?1"),
                params![from, to],
            )?;
        }
        Ok(())
    }
}

pub fn migrate_collab(conn: &rusqlite::Connection) -> Result<()> {
    let v: i64 = conn
        .query_row(
            "SELECT value FROM meta WHERE key='collab_schema'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if v < 1 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS comments(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL,
                parent INTEGER,
                kind TEXT NOT NULL DEFAULT 'comment',
                quote TEXT NOT NULL DEFAULT '',
                prefix TEXT NOT NULL DEFAULT '',
                suffix TEXT NOT NULL DEFAULT '',
                body TEXT NOT NULL,
                author TEXT NOT NULL,
                ts INTEGER NOT NULL,
                edited INTEGER,
                resolved INTEGER,
                resolved_by TEXT
             );
             CREATE INDEX IF NOT EXISTS comments_path ON comments(path, id);
             CREATE INDEX IF NOT EXISTS comments_parent ON comments(parent);
             CREATE TABLE IF NOT EXISTS suggestions(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL,
                ts INTEGER NOT NULL,
                author TEXT NOT NULL,
                old TEXT NOT NULL,
                new TEXT NOT NULL,
                reason TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'pending',
                decided INTEGER
             );
             CREATE INDEX IF NOT EXISTS suggestions_path ON suggestions(path, status);
             CREATE TABLE IF NOT EXISTS shares(
                token TEXT PRIMARY KEY,
                path TEXT NOT NULL,
                created INTEGER NOT NULL,
                expires INTEGER,
                views INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS shares_path ON shares(path);",
        )?;
    }
    if v != SCHEMA {
        conn.execute(
            "INSERT OR REPLACE INTO meta(key,value) VALUES('collab_schema',?1)",
            [SCHEMA.to_string()],
        )?;
    }
    Ok(())
}

pub trait CollabExt {
    fn comments(&self, path: &str, include_resolved: bool) -> Result<Vec<Comment>>;
    fn comment(&self, id: i64) -> Result<Option<Comment>>;
    #[allow(clippy::too_many_arguments)]
    fn add_comment(
        &self,
        path: &str,
        parent: Option<i64>,
        quote: &str,
        prefix: &str,
        suffix: &str,
        body: &str,
        author: &str,
    ) -> Result<i64>;
    fn edit_comment(&self, id: i64, body: &str) -> Result<bool>;
    fn delete_comment(&self, id: i64) -> Result<bool>;
    fn resolve_comment(&self, id: i64, by: Option<&str>) -> Result<bool>;
    fn toggle_reaction(&self, id: i64, emoji: &str, author: &str) -> Result<bool>;
    fn suggestions(&self, path: Option<&str>, pending_only: bool) -> Result<Vec<Suggestion>>;
    fn suggestion(&self, id: i64) -> Result<Option<Suggestion>>;
    fn add_suggestion(
        &self,
        path: &str,
        author: &str,
        old: &str,
        new: &str,
        reason: &str,
    ) -> Result<i64>;
    fn decide_suggestion(&self, id: i64, status: &str) -> Result<bool>;
    fn reopen_suggestion(&self, id: i64) -> Result<()>;
    fn pending_suggestion_count(&self) -> Result<i64>;
    fn shares(&self, path: Option<&str>) -> Result<Vec<Share>>;
    fn add_share(&self, token: &str, path: &str, expires: Option<i64>) -> Result<()>;
    fn delete_share(&self, token: &str) -> Result<bool>;
    fn open_share(&self, token: &str) -> Result<Option<String>>;
    fn count_share_view(&self, token: &str) -> Result<()>;
}

impl CollabExt for Index {
    // ------------------------------------------------------------ comments

    /// Threads of a note (roots with their replies, oldest first).
    fn comments(&self, path: &str, include_resolved: bool) -> Result<Vec<Comment>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {COMMENT_COLS} FROM comments WHERE path=?1 AND kind='comment' ORDER BY id"
        ))?;
        let mut all: Vec<Comment> = st
            .query_map([path], comment_row)?
            .collect::<Result<_, _>>()?;
        let mut rx = self.conn.prepare_cached(
            "SELECT parent, body, author FROM comments WHERE path=?1 AND kind='reaction' ORDER BY id",
        )?;
        let reactions: Vec<(i64, String, String)> = rx
            .query_map([path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (parent, emoji, author) in reactions {
            if let Some(c) = all.iter_mut().find(|c| c.id == parent) {
                match c.reactions.iter_mut().find(|(e, _)| *e == emoji) {
                    Some((_, who)) => who.push(author),
                    None => c.reactions.push((emoji, vec![author])),
                }
            }
        }
        if !include_resolved {
            let open: std::collections::HashSet<i64> = all
                .iter()
                .filter(|c| c.parent.is_none() && c.resolved.is_none())
                .map(|c| c.id)
                .collect();
            all.retain(|c| open.contains(&c.parent.unwrap_or(c.id)));
        }
        Ok(all)
    }

    fn comment(&self, id: i64) -> Result<Option<Comment>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COMMENT_COLS} FROM comments WHERE id=?1 AND kind='comment'"),
                [id],
                comment_row,
            )
            .optional()?)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_comment(
        &self,
        path: &str,
        parent: Option<i64>,
        quote: &str,
        prefix: &str,
        suffix: &str,
        body: &str,
        author: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO comments(path,parent,quote,prefix,suffix,body,author,ts) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![path, parent, quote, prefix, suffix, body, author, now_ms()],
        )?;
        let id = self.conn.last_insert_rowid();
        if let Some(p) = parent {
            // A reply reopens a resolved thread.
            self.conn.execute(
                "UPDATE comments SET resolved=NULL, resolved_by=NULL WHERE id=?1",
                [p],
            )?;
        }
        Ok(id)
    }

    fn edit_comment(&self, id: i64, body: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE comments SET body=?2, edited=?3 WHERE id=?1 AND kind='comment'",
            params![id, body, now_ms()],
        )? > 0)
    }

    fn delete_comment(&self, id: i64) -> Result<bool> {
        let n = self
            .conn
            .execute("DELETE FROM comments WHERE id=?1 OR parent=?1", [id])?;
        Ok(n > 0)
    }

    fn resolve_comment(&self, id: i64, by: Option<&str>) -> Result<bool> {
        let n = match by {
            Some(b) => self.conn.execute(
                "UPDATE comments SET resolved=?2, resolved_by=?3 WHERE id=?1 AND parent IS NULL",
                params![id, now_ms(), b],
            )?,
            None => self.conn.execute(
                "UPDATE comments SET resolved=NULL, resolved_by=NULL WHERE id=?1 AND parent IS NULL",
                [id],
            )?,
        };
        Ok(n > 0)
    }

    /// Adds the reaction, or takes it back when the same author already gave it.
    fn toggle_reaction(&self, id: i64, emoji: &str, author: &str) -> Result<bool> {
        let gone = self.conn.execute(
            "DELETE FROM comments WHERE kind='reaction' AND parent=?1 AND body=?2 AND author=?3",
            params![id, emoji, author],
        )?;
        if gone > 0 {
            return Ok(false);
        }
        let path: String =
            self.conn
                .query_row("SELECT path FROM comments WHERE id=?1", [id], |r| r.get(0))?;
        self.conn.execute(
            "INSERT INTO comments(path,parent,kind,body,author,ts) VALUES(?1,?2,'reaction',?3,?4,?5)",
            params![path, id, emoji, author, now_ms()],
        )?;
        Ok(true)
    }

    // ------------------------------------------------------------ suggestions

    fn suggestions(&self, path: Option<&str>, pending_only: bool) -> Result<Vec<Suggestion>> {
        let mut sql = String::from(
            "SELECT id,path,ts,author,old,new,reason,status,decided FROM suggestions WHERE 1=1",
        );
        if path.is_some() {
            sql.push_str(" AND path=?1");
        }
        if pending_only {
            sql.push_str(" AND status='pending'");
        }
        sql.push_str(" ORDER BY id DESC LIMIT 500");
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = match path {
            Some(p) => st
                .query_map([p], suggestion_row)?
                .collect::<Result<_, _>>()?,
            None => st
                .query_map([], suggestion_row)?
                .collect::<Result<_, _>>()?,
        };
        Ok(rows)
    }

    fn suggestion(&self, id: i64) -> Result<Option<Suggestion>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id,path,ts,author,old,new,reason,status,decided FROM suggestions WHERE id=?1",
                [id],
                suggestion_row,
            )
            .optional()?)
    }

    fn add_suggestion(
        &self,
        path: &str,
        author: &str,
        old: &str,
        new: &str,
        reason: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO suggestions(path,ts,author,old,new,reason) VALUES(?1,?2,?3,?4,?5,?6)",
            params![path, now_ms(), author, old, new, reason],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn decide_suggestion(&self, id: i64, status: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE suggestions SET status=?2, decided=?3 WHERE id=?1 AND status='pending'",
            params![id, status, now_ms()],
        )? > 0)
    }

    fn reopen_suggestion(&self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE suggestions SET status='pending', decided=NULL WHERE id=?1",
            [id],
        )?;
        Ok(())
    }

    fn pending_suggestion_count(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM suggestions WHERE status='pending'",
            [],
            |r| r.get(0),
        )?)
    }

    // ------------------------------------------------------------ shares

    fn shares(&self, path: Option<&str>) -> Result<Vec<Share>> {
        let map = |r: &Row| {
            Ok(Share {
                token: r.get(0)?,
                path: r.get(1)?,
                created: r.get(2)?,
                expires: r.get(3)?,
                views: r.get(4)?,
            })
        };
        let rows = match path {
            Some(p) => self
                .conn
                .prepare_cached("SELECT token,path,created,expires,views FROM shares WHERE path=?1 ORDER BY created")?
                .query_map([p], map)?
                .collect::<Result<_, _>>()?,
            None => self
                .conn
                .prepare_cached("SELECT token,path,created,expires,views FROM shares ORDER BY created")?
                .query_map([], map)?
                .collect::<Result<_, _>>()?,
        };
        Ok(rows)
    }

    fn add_share(&self, token: &str, path: &str, expires: Option<i64>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO shares(token,path,created,expires) VALUES(?1,?2,?3,?4)",
            params![token, path, now_ms(), expires],
        )?;
        Ok(())
    }

    fn delete_share(&self, token: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM shares WHERE token=?1", [token])?
            > 0)
    }

    fn count_share_view(&self, token: &str) -> Result<()> {
        self.conn
            .execute("UPDATE shares SET views=views+1 WHERE token=?1", [token])?;
        Ok(())
    }

    /// The note behind a live share link.
    fn open_share(&self, token: &str) -> Result<Option<String>> {
        let row: Option<(String, Option<i64>)> = self
            .conn
            .query_row(
                "SELECT path, expires FROM shares WHERE token=?1",
                [token],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((p, exp)) if exp.is_none_or(|e| e > now_ms()) => Ok(Some(p)),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_threads_and_migration() {
        let d = tempfile::tempdir().unwrap();
        let mut idx = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(CollabHook)),
        )
        .unwrap();
        let a = idx
            .add_comment("A.md", None, "word", "a ", " b", "hi", "web")
            .unwrap();
        idx.add_comment("A.md", Some(a), "", "", "", "reply", "mcp:claude")
            .unwrap();
        assert!(idx.toggle_reaction(a, "👍", "web").unwrap());
        assert_eq!(idx.comments("A.md", false).unwrap().len(), 2);
        assert_eq!(idx.comments("A.md", false).unwrap()[0].reactions.len(), 1);
        idx.resolve_comment(a, Some("web")).unwrap();
        assert!(idx.comments("A.md", false).unwrap().is_empty());
        assert_eq!(idx.comments("A.md", true).unwrap().len(), 2);
        idx.rename("A.md", "B.md").unwrap();
        assert_eq!(idx.comments("B.md", true).unwrap().len(), 2);
        drop(idx);
        // Re-opening keeps the data.
        let idx = Index::open_with_hook(
            &d.path().join("i.db"),
            Some(std::sync::Arc::new(CollabHook)),
        )
        .unwrap();
        assert_eq!(idx.comments("B.md", true).unwrap().len(), 2);
        let s = idx
            .add_suggestion("B.md", "mcp:x", "a", "b", "why")
            .unwrap();
        assert!(idx.decide_suggestion(s, "accepted").unwrap());
        assert!(!idx.decide_suggestion(s, "rejected").unwrap());
        idx.add_share("tok", "B.md", None).unwrap();
        assert_eq!(idx.open_share("tok").unwrap().as_deref(), Some("B.md"));
        idx.add_share("old", "B.md", Some(1)).unwrap();
        assert!(idx.open_share("old").unwrap().is_none());
    }
}
