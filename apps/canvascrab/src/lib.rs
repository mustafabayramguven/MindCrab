//! CanvasCrab: JSON Canvas (`.canvas`) boards stored in the vault.
//! Used by the `canvascrab` binary and by the full `mindcrab` app.

use crab_core::{App, AppError, Vault};
use serde_json::{Value, json};

fn canvas_path(path: &str) -> Result<String, AppError> {
    let mut p = Vault::clean(path).map_err(|e| AppError::BadRequest(e.to_string()))?;
    if !p.to_lowercase().ends_with(".canvas") {
        p.push_str(".canvas");
    }
    Ok(p)
}

pub fn list_canvases(app: &App) -> Result<Vec<String>, AppError> {
    Ok(app
        .idx()
        .all_file_paths()?
        .into_iter()
        .filter(|p| p.to_lowercase().ends_with(".canvas"))
        .collect())
}

const EMPTY: &str = r#"{"nodes":[],"edges":[]}"#;

pub fn read_canvas(app: &App, path: &str) -> Result<String, AppError> {
    let p = canvas_path(path)?;
    if !app.vault.abs(&p).is_file() {
        return Ok(EMPTY.into());
    }
    let text = app.vault.read(&p)?;
    // Obsidian writes a new board as an empty file.
    Ok(if text.trim().is_empty() {
        EMPTY.into()
    } else {
        text
    })
}

/// A board for the editor: its data and the hash the next save must name.
pub fn board(app: &App, path: &str) -> Result<Value, AppError> {
    let path = canvas_path(path)?;
    let text = read_canvas(app, &path)?;
    // Not shown as an empty board: the first change would then be saved over the file.
    let content: Value = serde_json::from_str(&text)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| AppError::BadRequest(format!("{path} is not a valid canvas file")))?;
    Ok(json!({ "path": path, "content": content, "hash": version(app, &path)? }))
}

/// Hash of the file on disk, `new` when there is none.
fn version(app: &App, path: &str) -> Result<String, AppError> {
    if !app.vault.exists(path) {
        return Ok("new".into());
    }
    Ok(crab_core::index::hash(&app.vault.read(path)?))
}

/// Writes a board and returns its path and new hash. `expected` is the hash the caller
/// read ([`board`]), `new` for a board that must not exist yet, `None` to overwrite.
pub fn write_canvas(
    app: &App,
    path: &str,
    content: &str,
    expected: Option<&str>,
    source: &str,
) -> Result<(String, String), AppError> {
    let p = canvas_path(path)?;
    let large = || AppError::BadRequest("canvas too large".into());
    if content.len() > crab_core::vault::MAX_NOTE_BYTES {
        return Err(large());
    }
    let v: Value = serde_json::from_str(content)
        .map_err(|e| AppError::BadRequest(format!("invalid canvas JSON: {e}")))?;
    if !v.get("nodes").is_some_and(Value::is_array) {
        return Err(AppError::BadRequest("canvas needs a 'nodes' array".into()));
    }
    let pretty = serde_json::to_string_pretty(&v).map_err(anyhow::Error::from)?;
    if pretty.len() > crab_core::vault::MAX_NOTE_BYTES {
        return Err(large());
    }
    let _w = app.wlock();
    if let Some(e) = expected
        && e != version(app, &p)?
    {
        return Err(AppError::Conflict(format!("{p} changed or already exists")));
    }
    app.vault.write(&p, pretty.as_bytes())?;
    if let Some(m) = app.vault.meta(&p) {
        let idx = app.idx();
        idx.upsert_file(&p, m.size as i64, m.mtime)?;
        if let Some((d, _)) = p.rsplit_once('/') {
            idx.add_folder(d)?;
        }
        idx.log_activity(source, "update", &p, None, None)?;
    }
    app.emit("canvas", &p, source);
    Ok((p, crab_core::index::hash(&pretty)))
}
