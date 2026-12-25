//! Vector chunk storage and queries for IntCrab semantic search.

use anyhow::Result;
use crab_core::index::{Index, hash};
use crab_core::note;
use rusqlite::{OptionalExtension, params};
use std::collections::{HashMap, HashSet};

pub fn migrate_vectors(conn: &rusqlite::Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS chunks(
            path TEXT NOT NULL REFERENCES notes(path) ON DELETE CASCADE,
            idx INTEGER NOT NULL,
            hash TEXT NOT NULL,
            text TEXT NOT NULL,
            vec BLOB,
            PRIMARY KEY(path, idx)
        );
        CREATE INDEX IF NOT EXISTS chunks_pending ON chunks(path) WHERE vec IS NULL;",
    )?;
    Ok(())
}

pub trait VectorsExt {
    fn rechunk_missing(&mut self) -> Result<usize>;
    fn drop_pending_chunks(&self) -> Result<usize>;
    fn ensure_vector_space(&mut self, fingerprint: &str) -> Result<bool>;
    fn pending_chunks(
        &self,
        limit: usize,
        hidden: &HashSet<String>,
    ) -> Result<Vec<(String, i64, String, String)>>;
    fn store_vectors(&mut self, rows: &[(String, i64, String, Vec<f32>)]) -> Result<()>;
    fn embed_stats(&self, hidden: &HashSet<String>) -> Result<(i64, i64)>;
    fn load_vectors(&self) -> Result<Vec<(String, i64, Vec<f32>)>>;
    fn chunk_text(&self, path: &str, idx: i64) -> Result<Option<String>>;
}

impl VectorsExt for Index {
    /// Creates chunks for notes that have none (semantic search was just turned on). After a
    /// chunker change, or a run without an embedder (notes may have changed meanwhile), every
    /// note is re-chunked once instead; chunks whose text is unchanged keep their vectors.
    fn rechunk_missing(&mut self) -> Result<usize> {
        let version: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key='chunker'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let all = version.as_deref() != Some(crate::embed::CHUNKER_VERSION);
        let rows: Vec<(String, String)> = {
            let mut st = self.conn.prepare(if all {
                "SELECT path, content FROM notes"
            } else {
                "SELECT path, content FROM notes WHERE path NOT IN (SELECT DISTINCT path FROM chunks)"
            })?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?
        };
        let tx = self.conn.transaction()?;
        for (path, content) in &rows {
            let p = note::parse(path, content);
            write_chunks(&tx, path, &crate::embed::chunk(&p.title, &p.body))?;
        }
        tx.execute(
            "INSERT INTO meta(key,value) VALUES('chunker',?1) ON CONFLICT(key) DO UPDATE SET value=?1",
            [crate::embed::CHUNKER_VERSION],
        )?;
        tx.commit()?;
        self.data_gen += 1;
        Ok(rows.len())
    }

    /// Without an embedder, chunks still waiting for a vector are dead weight; embedded ones
    /// are kept for when semantic search comes back. Chunks aren't kept up to date meanwhile,
    /// so the next run with an embedder re-chunks every note (see `rechunk_missing`).
    fn drop_pending_chunks(&self) -> Result<usize> {
        self.conn
            .execute("DELETE FROM meta WHERE key='chunker'", [])?;
        Ok(self
            .conn
            .execute("DELETE FROM chunks WHERE vec IS NULL", [])?)
    }

    /// Records which embedding model the stored vectors belong to; wipes them if it changed.
    fn ensure_vector_space(&mut self, fingerprint: &str) -> Result<bool> {
        let cur: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key='vector_space'", [], |r| {
                r.get(0)
            })
            .optional()?;
        if cur.as_deref() == Some(fingerprint) {
            return Ok(false);
        }
        self.conn.execute("UPDATE chunks SET vec=NULL", [])?;
        self.conn.execute(
            "INSERT INTO meta(key,value) VALUES('vector_space',?1) ON CONFLICT(key) DO UPDATE SET value=?1",
            [fingerprint],
        )?;
        self.data_gen += 1;
        Ok(cur.is_some())
    }

    /// Chunks that still need a vector: (path, idx, hash, text). Chunks the API rejected
    /// hold an empty vector, so they aren't retried until their text changes. Notes hidden
    /// from AI are left out: their text must not reach the embeddings provider.
    fn pending_chunks(
        &self,
        limit: usize,
        hidden: &HashSet<String>,
    ) -> Result<Vec<(String, i64, String, String)>> {
        let mut st = self.conn.prepare(
            "SELECT path, idx, hash, text FROM chunks WHERE vec IS NULL ORDER BY path, idx",
        )?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        Ok(rows
            .filter(|r| r.as_ref().map_or(true, |r| !hidden.contains(&r.0)))
            .take(limit)
            .collect::<Result<_, _>>()?)
    }

    /// Stores vectors; rows whose chunk changed meanwhile (hash mismatch) are skipped.
    /// An empty vector marks a chunk the API rejects: no longer pending, never searched.
    fn store_vectors(&mut self, rows: &[(String, i64, String, Vec<f32>)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut st =
                tx.prepare("UPDATE chunks SET vec=?4 WHERE path=?1 AND idx=?2 AND hash=?3")?;
            for (p, i, h, v) in rows {
                st.execute(params![p, i, h, crate::embed::to_blob(v)])?;
            }
        }
        tx.commit()?;
        self.data_gen += 1;
        Ok(())
    }

    /// (chunks done — embedded, or skipped as rejected —, all chunks), without `hidden` notes
    fn embed_stats(&self, hidden: &HashSet<String>) -> Result<(i64, i64)> {
        let mut st = self
            .conn
            .prepare("SELECT path, COUNT(vec), COUNT(*) FROM chunks GROUP BY path")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))?;
        let mut sum = (0, 0);
        for row in rows {
            let (path, done, all): (String, i64, i64) = row?;
            if !hidden.contains(&path) {
                sum = (sum.0 + done, sum.1 + all);
            }
        }
        Ok(sum)
    }

    fn load_vectors(&self) -> Result<Vec<(String, i64, Vec<f32>)>> {
        let mut st = self
            .conn
            .prepare("SELECT path, idx, vec FROM chunks WHERE length(vec) > 0")?;
        Ok(st
            .query_map([], |r| {
                let b: Vec<u8> = r.get(2)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    crate::embed::from_blob(&b),
                ))
            })?
            .collect::<Result<_, _>>()?)
    }

    fn chunk_text(&self, path: &str, idx: i64) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT text FROM chunks WHERE path=?1 AND idx=?2",
                params![path, idx],
                |r| r.get(0),
            )
            .optional()?)
    }
}

/// Stores chunks, keeping the vectors of chunks whose text didn't change — wherever they
/// moved, so text inserted near the top doesn't re-embed everything below it.
pub fn write_chunks(tx: &rusqlite::Transaction, path: &str, chunks: &[String]) -> Result<()> {
    let mut old_hashes: HashMap<i64, String> = HashMap::new();
    let mut old_vecs: HashMap<String, Vec<u8>> = HashMap::new();
    {
        let mut q = tx.prepare_cached("SELECT idx, hash, vec FROM chunks WHERE path=?1")?;
        for row in q.query_map([path], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<Vec<u8>>>(2)?,
            ))
        })? {
            let (i, h, v) = row?;
            if let Some(v) = v {
                old_vecs.insert(h.clone(), v);
            }
            old_hashes.insert(i, h);
        }
    }
    let mut put = tx.prepare_cached(
        "INSERT INTO chunks(path,idx,hash,text,vec) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(path,idx) DO UPDATE SET hash=?3, text=?4, vec=?5",
    )?;
    for (i, c) in chunks.iter().enumerate() {
        let h = hash(c);
        if old_hashes.get(&(i as i64)) != Some(&h) {
            put.execute(params![path, i as i64, h, c, old_vecs.get(&h)])?;
        }
    }
    tx.execute(
        "DELETE FROM chunks WHERE path=?1 AND idx>=?2",
        params![path, chunks.len() as i64],
    )?;
    Ok(())
}

/// Sorted tags of note `n`, joined with U+001F.
#[allow(dead_code)]
const TAGS_SQL: &str = "(SELECT group_concat(tag, char(31)) FROM (SELECT tag FROM tags t WHERE t.path = n.path ORDER BY tag))";
