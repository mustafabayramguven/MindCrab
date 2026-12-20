//! CanvasCrab: JSON Canvas (`.canvas`) boards stored in the vault.
//! Used by the `canvascrab` binary and by the full `mindcrab` app.

use crab_core::{App, AppError, Vault};
use serde_json::Value;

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

pub fn read_canvas(app: &App, path: &str) -> Result<String, AppError> {
    let p = canvas_path(path)?;
    if !app.vault.abs(&p).is_file() {
        return Ok(r#"{"nodes":[],"edges":[]}"#.into());
    }
    Ok(app.vault.read(&p)?)
}

pub fn write_canvas(
    app: &App,
    path: &str,
    content: &str,
    source: &str,
) -> Result<String, AppError> {
    let p = canvas_path(path)?;
    let v: Value = serde_json::from_str(content)
        .map_err(|e| AppError::BadRequest(format!("invalid canvas JSON: {e}")))?;
    if !v.get("nodes").is_some_and(Value::is_array) {
        return Err(AppError::BadRequest("canvas needs a 'nodes' array".into()));
    }
    if content.len() > crab_core::vault::MAX_NOTE_BYTES {
        return Err(AppError::BadRequest("canvas too large".into()));
    }
    let _w = app.wlock();
    let pretty = serde_json::to_string_pretty(&v).map_err(anyhow::Error::from)?;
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
    Ok(p)
}
