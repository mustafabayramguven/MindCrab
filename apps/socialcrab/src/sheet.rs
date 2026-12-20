//! Writes snapshots into smart tables. Rows are matched by a key column and only
//! the columns MindCrab owns are touched, so columns and notes you add stay put.

use super::{Platform, Snapshot};
use anyhow::{Result, anyhow};
use crab_core::tables::{self, Table};
use crab_core::{App, AppError};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

fn platform_col() -> Value {
    json!({"name": "Platform", "type": "select", "options": [
        {"name": "YouTube", "color": "red"},
        {"name": "Instagram", "color": "pink"},
        {"name": "TikTok", "color": "teal"}
    ]})
}

fn n(name: &str) -> Value {
    json!({"name": name, "type": "number"})
}

struct Spec {
    file: &'static str,
    title: &'static str,
    id: &'static str,
    intro: &'static str,
    columns: Vec<Value>,
    key: &'static str,
    sort: Option<(&'static str, bool)>,
    /// Markdown put under the table when the note is first created (charts).
    after: &'static str,
}

fn videos_spec() -> Spec {
    Spec {
        file: "Videolar",
        title: "Videolar",
        id: "videolar",
        intro: "YouTube, Instagram ve TikTok içeriklerin. MindCrab sayıları düzenli olarak resmi API'lerden günceller; eklediğin yeni sütunlara dokunmaz.",
        columns: vec![
            platform_col(),
            json!({"name": "Başlık", "type": "text"}),
            json!({"name": "Tür", "type": "select", "options": [
                {"name": "Short", "color": "red"}, {"name": "Video", "color": "orange"},
                {"name": "Reel", "color": "pink"}, {"name": "Gönderi", "color": "purple"},
                {"name": "Albüm", "color": "blue"}, {"name": "TikTok", "color": "teal"}
            ]}),
            json!({"name": "Tarih", "type": "date"}),
            n("İzlenme"),
            n("Beğeni"),
            n("Yorum"),
            n("Paylaşım"),
            n("Kaydetme"),
            n("Erişim"),
            n("Ort. izleme (sn)"),
            n("Süre (sn)"),
            json!({"name": "Link", "type": "url"}),
        ],
        key: "Link",
        sort: Some(("Tarih", true)),
        after: "\n```chart\ntype: bar\ntable: videolar\nx: Platform\ny: İzlenme\ntitle: Platformlara göre toplam izlenme\n```\n",
    }
}

fn accounts_spec() -> Spec {
    Spec {
        file: "Hesaplar",
        title: "Hesaplar",
        id: "hesaplar",
        intro: "Bağlı hesapların son durumu. Instagram ve TikTok'ta toplam izlenme, çekilen içeriklerin toplamıdır.",
        columns: vec![
            platform_col(),
            json!({"name": "Hesap", "type": "text"}),
            n("Takipçi"),
            n("Takip"),
            n("Toplam izlenme"),
            n("Toplam beğeni"),
            n("İçerik"),
            json!({"name": "Güncellendi", "type": "text"}),
            json!({"name": "Link", "type": "url"}),
        ],
        key: "Platform",
        sort: None,
        after: "\n```chart\ntype: bar\ntable: hesaplar\nx: Platform\ny: Takipçi\ntitle: Takipçi\n```\n",
    }
}

fn history_spec() -> Spec {
    Spec {
        file: "Geçmiş",
        title: "Geçmiş",
        id: "gecmis",
        intro: "Her gün için bir satır: takipçi ve izlenme sayılarının nasıl değiştiğini gösterir.",
        columns: vec![
            json!({"name": "Tarih", "type": "date"}),
            n("YouTube abone"),
            n("YouTube izlenme"),
            n("Instagram takipçi"),
            n("Instagram izlenme"),
            n("TikTok takipçi"),
            n("TikTok izlenme"),
            n("TikTok beğeni"),
        ],
        key: "Tarih",
        sort: Some(("Tarih", false)),
        after: "\n```chart\ntype: line\ntable: gecmis\nx: Tarih\ny: YouTube abone, Instagram takipçi, TikTok takipçi\ntitle: Takipçi\n```\n\n```chart\ntype: line\ntable: gecmis\nx: Tarih\ny: YouTube izlenme, Instagram izlenme, TikTok izlenme\ntitle: İzlenme\n```\n",
    }
}

type Row = Map<String, Value>;

fn put(r: &mut Row, k: &str, v: Option<Value>) {
    if let Some(v) = v {
        r.insert(k.into(), v);
    }
}

fn u(v: Option<u64>) -> Option<Value> {
    v.map(|x| json!(x))
}

fn f(v: Option<f64>) -> Option<Value> {
    v.map(|x| json!((x * 10.0).round() / 10.0))
}

pub fn write(app: &App, dir: &str, snaps: &[Snapshot]) -> Result<()> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();

    let mut video_rows = Vec::new();
    for s in snaps {
        for v in &s.videos {
            let mut r = Row::new();
            r.insert("Platform".into(), json!(s.platform.label()));
            r.insert("Başlık".into(), json!(v.title));
            r.insert("Tür".into(), json!(v.kind));
            if !v.date.is_empty() {
                r.insert("Tarih".into(), json!(v.date));
            }
            put(&mut r, "İzlenme", u(v.views));
            put(&mut r, "Beğeni", u(v.likes));
            put(&mut r, "Yorum", u(v.comments));
            put(&mut r, "Paylaşım", u(v.shares));
            put(&mut r, "Kaydetme", u(v.saves));
            put(&mut r, "Erişim", u(v.reach));
            put(&mut r, "Ort. izleme (sn)", f(v.avg_watch_s));
            put(&mut r, "Süre (sn)", f(v.duration_s));
            r.insert("Link".into(), json!(v.url));
            video_rows.push(r);
        }
    }

    let mut account_rows = Vec::new();
    let mut day = Row::new();
    day.insert("Tarih".into(), json!(super::today()));
    for s in snaps {
        let a = &s.account;
        let mut r = Row::new();
        r.insert("Platform".into(), json!(s.platform.label()));
        r.insert("Hesap".into(), json!(a.name));
        put(&mut r, "Takipçi", u(a.followers));
        put(&mut r, "Takip", u(a.following));
        put(&mut r, "Toplam izlenme", u(a.total_views));
        put(&mut r, "Toplam beğeni", u(a.total_likes));
        put(&mut r, "İçerik", u(a.items));
        r.insert("Güncellendi".into(), json!(stamp));
        if !a.url.is_empty() {
            r.insert("Link".into(), json!(a.url));
        }
        account_rows.push(r);
        match s.platform {
            Platform::YouTube => {
                put(&mut day, "YouTube abone", u(a.followers));
                put(&mut day, "YouTube izlenme", u(a.total_views));
            }
            Platform::Instagram => {
                put(&mut day, "Instagram takipçi", u(a.followers));
                put(&mut day, "Instagram izlenme", u(a.total_views));
            }
            Platform::TikTok => {
                put(&mut day, "TikTok takipçi", u(a.followers));
                put(&mut day, "TikTok izlenme", u(a.total_views));
                put(&mut day, "TikTok beğeni", u(a.total_likes));
            }
        }
    }

    upsert(app, dir, &videos_spec(), &video_rows)?;
    upsert(app, dir, &accounts_spec(), &account_rows)?;
    upsert(app, dir, &history_spec(), &[day])?;
    Ok(())
}

/// The note's content with `rows` merged into the spec's table (created when missing).
fn merge(content: Option<&str>, spec: &Spec, rows: &[Row]) -> Result<String> {
    let fresh = || -> Result<Table> {
        Table::new(
            Some(spec.id),
            &Value::Array(spec.columns.clone()),
            &json!([]),
        )
        .map_err(|e| anyhow!(e))
    };
    let (mut content, created) = match content {
        Some(c) => (c.to_string(), false),
        None => {
            let t = fresh()?;
            (
                format!(
                    "# {}\n\n{}\n\n{}\n{}",
                    spec.title,
                    spec.intro,
                    t.to_markdown(),
                    spec.after
                ),
                true,
            )
        }
    };
    let mut all = tables::find(&content);
    if !all.iter().any(|t| t.id.as_deref() == Some(spec.id)) {
        // The table was deleted from the note: add it back at the end.
        let t = fresh()?;
        if !content.ends_with('\n') {
            content.push('\n');
        }
        content.push('\n');
        content.push_str(&t.to_markdown());
        content.push('\n');
        all = tables::find(&content);
    }
    let _ = created;
    let mut t = tables::pick(&all, Some(spec.id))
        .map_err(|e| anyhow!(e))?
        .clone();

    for c in &spec.columns {
        let name = c["name"].as_str().unwrap_or_default();
        if !t.header.iter().any(|h| h == name) {
            t.apply(&json!({"op": "add_column", "name": name, "type": c["type"], "options": c.get("options")}))
                .map_err(|e| anyhow!(e))?;
        }
    }
    let key_i = t
        .header
        .iter()
        .position(|h| h == spec.key)
        .ok_or_else(|| anyhow!("no {} column", spec.key))?;
    let mut by_key: HashMap<String, usize> = t
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r[key_i].replace("\\|", "|").trim().to_string(), i))
        .collect();
    for r in rows {
        let Some(k) = r.get(spec.key).map(|v| {
            v.as_str()
                .map(String::from)
                .unwrap_or_else(|| v.to_string())
        }) else {
            continue;
        };
        if k.trim().is_empty() {
            continue;
        }
        match by_key.get(k.trim()) {
            Some(&i) => t.apply(&json!({"op": "set", "row": i, "values": r})),
            None => {
                by_key.insert(k.trim().to_string(), t.rows.len());
                t.apply(&json!({"op": "add_row", "values": r}))
            }
        }
        .map_err(|e| anyhow!("{}: {e}", spec.file))?;
    }
    if let Some((by, desc)) = spec.sort {
        t.apply(&json!({"op": "sort", "by": by, "desc": desc}))
            .map_err(|e| anyhow!(e))?;
    }
    Ok(tables::splice(&content, t.start, t.end, &t.to_markdown()))
}

fn upsert(app: &App, dir: &str, spec: &Spec, rows: &[Row]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let path = if dir.is_empty() {
        format!("{}.md", spec.file)
    } else {
        format!("{dir}/{}.md", spec.file)
    };
    // One retry when the note changes between our read and write (someone typing).
    for attempt in 0..2 {
        let current = if app.vault.exists(&path) {
            Some(app.vault.read(&path)?)
        } else {
            None
        };
        let updated = merge(current.as_deref(), spec, rows)?;
        if current.as_deref() == Some(updated.as_str()) {
            return Ok(());
        }
        let hash = current.as_deref().map(crab_core::index::hash);
        match app.write_note(&path, &updated, hash.as_deref(), "social") {
            Ok(_) => return Ok(()),
            Err(AppError::Conflict(_)) if attempt == 0 => continue,
            Err(e) => return Err(anyhow!("{path}: {e}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Account, Video};
    use super::*;

    fn snap(views: u64) -> Snapshot {
        Snapshot {
            platform: Platform::YouTube,
            account: Account {
                name: "shabyous".into(),
                url: "https://www.youtube.com/@shabyous".into(),
                followers: Some(120),
                total_views: Some(5000),
                items: Some(2),
                ..Default::default()
            },
            videos: vec![
                Video {
                    title: "SCP-173 | heykel".into(),
                    url: "https://youtu.be/a".into(),
                    date: "2026-12-01".into(),
                    kind: "Short".into(),
                    views: Some(views),
                    likes: Some(10),
                    ..Default::default()
                },
                Video {
                    title: "İkinci".into(),
                    url: "https://youtu.be/b".into(),
                    date: "2026-12-10".into(),
                    kind: "Short".into(),
                    views: Some(7),
                    ..Default::default()
                },
            ],
            notes: vec![],
        }
    }

    #[test]
    fn creates_then_updates_in_place_and_keeps_user_columns() {
        let spec = videos_spec();
        let rows = |s: &Snapshot| {
            let d = tempfile::tempdir().unwrap();
            let app = App::open(d.path(), None, Default::default()).unwrap();
            write(&app, "Sosyal", std::slice::from_ref(s)).unwrap();
            app.vault.read("Sosyal/Videolar.md").unwrap()
        };
        let first = rows(&snap(100));
        let t = tables::pick(&tables::find(&first), Some("videolar"))
            .unwrap()
            .clone();
        assert_eq!(t.rows.len(), 2);
        // Newest first.
        assert!(t.rows[0].last().unwrap().contains("/b"));
        assert!(first.contains("```chart"));
        assert!(first.contains("SCP-173 \\| heykel"));

        // The user adds a column and fills it in; a new run changes the views only.
        let mut tt = t.clone();
        tt.apply(&json!({"op":"add_column","name":"Not","type":"text"}))
            .unwrap();
        tt.apply(&json!({"op":"set","row":1,"values":{"Not":"iyi gitti"}}))
            .unwrap();
        let edited = tables::splice(&first, tt.start, tt.end, &tt.to_markdown());
        let merged = merge(Some(&edited), &spec, &{
            let d = tempfile::tempdir().unwrap();
            let app = App::open(d.path(), None, Default::default()).unwrap();
            let _ = app;
            let mut r = Row::new();
            r.insert("Link".into(), json!("https://youtu.be/a"));
            r.insert("İzlenme".into(), json!(250));
            vec![r]
        })
        .unwrap();
        let t2 = tables::pick(&tables::find(&merged), Some("videolar"))
            .unwrap()
            .clone();
        assert_eq!(t2.rows.len(), 2);
        let view_i = t2.header.iter().position(|h| h == "İzlenme").unwrap();
        let note_i = t2.header.iter().position(|h| h == "Not").unwrap();
        let a = t2
            .rows
            .iter()
            .find(|r| r.iter().any(|c| c.contains("/a")))
            .unwrap();
        assert_eq!(a[view_i], "250");
        assert_eq!(a[note_i], "iyi gitti");
        // Same data again: nothing changes.
        assert_eq!(merge(Some(&merged), &spec, &[]).unwrap(), merged);
    }

    #[test]
    fn history_is_one_row_per_day() {
        let d = tempfile::tempdir().unwrap();
        let app = App::open(d.path(), None, Default::default()).unwrap();
        write(&app, "Sosyal", &[snap(1)]).unwrap();
        write(&app, "Sosyal", &[snap(2)]).unwrap();
        let h = app.vault.read("Sosyal/Geçmiş.md").unwrap();
        let t = tables::pick(&tables::find(&h), Some("gecmis"))
            .unwrap()
            .clone();
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0][1], "120");
        let acc = app.vault.read("Sosyal/Hesaplar.md").unwrap();
        assert!(acc.contains("shabyous"));
    }
}
