//! Writes snapshots into smart tables. Rows are matched by a key column and only
//! the columns TideCrab owns are touched, so columns and notes you add stay put.

use super::{Platform, Snapshot, Table as Part};
use crate::sink::{Sink, Written};
use anyhow::{Result, anyhow};
use crab_core::tables::{self, Table};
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
    /// Columns that together identify a row.
    key: &'static [&'static str],
    /// Rows of the platforms in this run are replaced, not merged (breakdowns,
    /// where a value that drops out of the top list must go).
    replace: bool,
    /// Rows whose Tarih is older than this many days are dropped (notes that
    /// only ever gain rows would otherwise grow without end).
    keep_days: Option<i64>,
    sort: Option<(&'static str, bool)>,
    /// Markdown put under the table when the note is first created (charts).
    after: &'static str,
}

fn videos_spec() -> Spec {
    Spec {
        file: "Videolar",
        title: "Videolar",
        id: "videolar",
        intro: "YouTube, Instagram ve TikTok içeriklerin. TideCrab sayıları düzenli olarak resmi API'lerden günceller; eklediğin yeni sütunlara dokunmaz.",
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
            n("İzlenme süresi (dk)"),
            n("İzlenme %"),
            n("Sonuna kadar %"),
            n("Atlama %"),
            n("Yeni takipçi"),
            n("Kaybedilen abone"),
            n("Profil ziyareti"),
            n("Etkileşim"),
            n("Beğenmeme"),
            n("Listeye ekleme"),
            n("Gelir ($)"),
            json!({"name": "Link", "type": "url"}),
        ],
        key: &["Link"],
        replace: false,
        keep_days: None,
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
            n("28 gün izlenme"),
            n("28 gün izlenme süresi (dk)"),
            n("28 gün yeni takipçi"),
            n("28 gün kaybedilen"),
            n("28 gün profil ziyareti"),
            n("28 gün erişim"),
            n("28 gün etkileşen hesap"),
            n("28 gün etkileşim"),
            n("28 gün site tıklaması"),
            n("28 gün gelir ($)"),
            json!({"name": "Güncellendi", "type": "text"}),
            json!({"name": "Link", "type": "url"}),
        ],
        key: &["Platform"],
        replace: false,
        keep_days: None,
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
        key: &["Tarih"],
        replace: false,
        keep_days: None,
        sort: Some(("Tarih", false)),
        after: "\n```chart\ntype: line\ntable: gecmis\nx: Tarih\ny: YouTube abone, Instagram takipçi, TikTok takipçi\ntitle: Takipçi\n```\n\n```chart\ntype: line\ntable: gecmis\nx: Tarih\ny: YouTube izlenme, Instagram izlenme, TikTok izlenme\ntitle: İzlenme\n```\n",
    }
}

fn breakdown_spec(part: Part) -> Spec {
    let (file, id, intro, kind_col, after) = match part {
        Part::Audience => (
            "Kitle",
            "kitle",
            "Seni kim izliyor: yaş, cinsiyet, ülke, şehir, cihaz ve abone olup olmadığı. YouTube son 28 günü, Instagram bu ayı gösterir. Her çekimde platformun satırları baştan yazılır.",
            "Tür",
            "",
        ),
        Part::Traffic => (
            "Trafik",
            "trafik",
            "İzlenmeler nereden geliyor: trafik kaynağı, oynatma yeri ve paylaşıldığı yer (son 28 gün; TikTok'ta video başına oranların izlenmeye göre ortalaması). Her çekimde platformun satırları baştan yazılır.",
            "Tür",
            "",
        ),
    };
    Spec {
        file,
        title: file,
        id,
        intro,
        columns: vec![
            platform_col(),
            json!({"name": kind_col, "type": "text"}),
            json!({"name": "Değer", "type": "text"}),
            n("Oran (%)"),
            n("İzlenme"),
            n("İzlenme süresi (dk)"),
            n("Sayı"),
        ],
        key: &["Platform", "Tür", "Değer"],
        replace: true,
        keep_days: None,
        sort: None,
        after,
    }
}

fn daily_spec() -> Spec {
    Spec {
        file: "Günlük",
        title: "Günlük",
        id: "gunluk",
        intro: "Platform başına son 28 günün günlük sayıları. Platformlar sonradan düzeltme yaptığı için son günler her çekimde yeniden yazılır.",
        columns: vec![
            json!({"name": "Tarih", "type": "date"}),
            platform_col(),
            n("İzlenme"),
            n("İzlenme süresi (dk)"),
            n("Takipçi"),
            n("Yeni takipçi"),
            n("Kaybedilen"),
            n("Profil ziyareti"),
            n("Erişim"),
            n("Beğeni"),
            n("Yorum"),
            n("Paylaşım"),
            n("Gelir ($)"),
        ],
        key: &["Tarih", "Platform"],
        replace: false,
        keep_days: Some(400),
        sort: Some(("Tarih", true)),
        after: "",
    }
}

const RETENTION_COLS: [&str; 11] = [
    "%0", "%10", "%20", "%30", "%40", "%50", "%60", "%70", "%80", "%90", "%100",
];

fn retention_spec() -> Spec {
    let mut columns = vec![
        platform_col(),
        json!({"name": "Başlık", "type": "text"}),
        json!({"name": "Tarih", "type": "date"}),
    ];
    columns.extend(RETENTION_COLS.iter().map(|c| n(c)));
    columns.push(n("Benzerlerine göre"));
    columns.push(json!({"name": "Link", "type": "url"}));
    Spec {
        file: "İzleyici tutma",
        title: "İzleyici tutma",
        id: "tutma",
        intro: "En yeni videoların izleyici tutma eğrisi: videonun %10, %20 … %100'ünde izleyicilerin yüzde kaçı hâlâ izliyor. Shorts'ta tekrar izlemeler yüzünden %100'ü geçebilir. \"Benzerlerine göre\" 0 ile 1 arasıdır; 0,5'in üstü benzer uzunluktaki videolardan iyi demektir (yalnızca YouTube).",
        columns,
        key: &["Link"],
        replace: false,
        keep_days: None,
        sort: Some(("Tarih", true)),
        after: "\n```chart\ntype: bar\ntable: tutma\nx: Başlık\ny: %50\ntitle: Videonun yarısında kalan izleyici (%)\n```\n",
    }
}

fn stories_spec() -> Spec {
    Spec {
        file: "Hikayeler",
        title: "Hikayeler",
        id: "hikayeler",
        intro: "Instagram hikayeleri. Instagram hikaye verisini yalnızca 24 saat verir; TideCrab o süre içinde gördüğü son sayıları saklar, eski satırlar silinmez.",
        columns: vec![
            json!({"name": "Tarih", "type": "date"}),
            json!({"name": "Tür", "type": "select", "options": [
                {"name": "Fotoğraf", "color": "purple"}, {"name": "Video", "color": "pink"}
            ]}),
            n("İzlenme"),
            n("Erişim"),
            n("Yanıt"),
            n("Paylaşım"),
            n("Etkileşim"),
            n("Takip"),
            n("Profil ziyareti"),
            n("İleri dokunma"),
            n("Geri dokunma"),
            n("Çıkış"),
            n("Sonraki hesap"),
            json!({"name": "Link", "type": "url"}),
        ],
        key: &["Link"],
        replace: false,
        keep_days: Some(180),
        sort: Some(("Tarih", true)),
        after: "",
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
    v.filter(|x| x.is_finite())
        .map(|x| json!((x * 10.0).round() / 10.0))
}

/// A YYYY-MM-DD date, or nothing: a date column refuses anything else, and one
/// odd value from an API must not stop the whole note from being written.
fn date(s: &str) -> Option<Value> {
    chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .ok()
        .map(|d| json!(d.format("%Y-%m-%d").to_string()))
}

fn money(v: Option<f64>) -> Option<Value> {
    v.filter(|x| x.is_finite())
        .map(|x| json!((x * 100.0).round() / 100.0))
}

pub fn write(sink: &dyn Sink, dir: &str, snaps: &[Snapshot]) -> Result<()> {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();

    let mut video_rows = Vec::new();
    for s in snaps {
        for v in &s.videos {
            let mut r = Row::new();
            r.insert("Platform".into(), json!(s.platform.label()));
            r.insert("Başlık".into(), json!(v.title));
            r.insert("Tür".into(), json!(v.kind));
            put(&mut r, "Tarih", date(&v.date));
            put(&mut r, "İzlenme", u(v.views));
            put(&mut r, "Beğeni", u(v.likes));
            put(&mut r, "Yorum", u(v.comments));
            put(&mut r, "Paylaşım", u(v.shares));
            put(&mut r, "Kaydetme", u(v.saves));
            put(&mut r, "Erişim", u(v.reach));
            put(&mut r, "Ort. izleme (sn)", f(v.avg_watch_s));
            put(&mut r, "Süre (sn)", f(v.duration_s));
            put(&mut r, "İzlenme süresi (dk)", f(v.minutes));
            put(&mut r, "İzlenme %", f(v.view_pct));
            put(&mut r, "Sonuna kadar %", f(v.full_pct));
            put(&mut r, "Atlama %", f(v.skip_pct));
            put(&mut r, "Yeni takipçi", u(v.new_followers));
            put(&mut r, "Kaybedilen abone", u(v.lost_followers));
            put(&mut r, "Profil ziyareti", u(v.profile_visits));
            put(&mut r, "Etkileşim", u(v.interactions));
            put(&mut r, "Beğenmeme", u(v.dislikes));
            put(&mut r, "Listeye ekleme", u(v.playlist_adds));
            put(&mut r, "Gelir ($)", money(v.revenue));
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
        r.insert("Hesap".into(), json!(super::one_line(&a.name)));
        put(&mut r, "Takipçi", u(a.followers));
        put(&mut r, "Takip", u(a.following));
        put(&mut r, "Toplam izlenme", u(a.total_views));
        put(&mut r, "Toplam beğeni", u(a.total_likes));
        put(&mut r, "İçerik", u(a.items));
        let rc = &a.recent;
        put(&mut r, "28 gün izlenme", u(rc.views));
        put(&mut r, "28 gün izlenme süresi (dk)", f(rc.minutes));
        put(&mut r, "28 gün yeni takipçi", u(rc.new_followers));
        put(&mut r, "28 gün kaybedilen", u(rc.lost_followers));
        put(&mut r, "28 gün profil ziyareti", u(rc.profile_views));
        put(&mut r, "28 gün erişim", u(rc.reach));
        put(&mut r, "28 gün etkileşen hesap", u(rc.engaged));
        put(&mut r, "28 gün etkileşim", u(rc.interactions));
        put(&mut r, "28 gün site tıklaması", u(rc.website_clicks));
        put(&mut r, "28 gün gelir ($)", money(rc.revenue));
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
            Platform::TikTok | Platform::TikTokBusiness => {
                put(&mut day, "TikTok takipçi", u(a.followers));
                put(&mut day, "TikTok izlenme", u(a.total_views));
                put(&mut day, "TikTok beğeni", u(a.total_likes));
            }
        }
    }

    upsert(sink, dir, &videos_spec(), &video_rows, &[])?;
    upsert(sink, dir, &accounts_spec(), &account_rows, &[])?;
    upsert(sink, dir, &history_spec(), &[day], &[])?;

    for part in [Part::Audience, Part::Traffic] {
        let mut rows = Vec::new();
        let mut replaced = Vec::new();
        for s in snaps {
            for (p, sl) in &s.breakdowns {
                if *p != part {
                    continue;
                }
                let mut r = Row::new();
                r.insert("Platform".into(), json!(s.platform.label()));
                r.insert("Tür".into(), json!(sl.kind));
                r.insert("Değer".into(), json!(super::one_line(&sl.value)));
                put(&mut r, "Oran (%)", f(sl.share));
                put(&mut r, "İzlenme", u(sl.views));
                put(&mut r, "İzlenme süresi (dk)", f(sl.minutes));
                put(&mut r, "Sayı", u(sl.count));
                rows.push(r);
                // Replace only what this run brought: a report that failed
                // keeps the rows of the last run that had it.
                let pair = (s.platform.label(), sl.kind.as_str());
                if !replaced.contains(&pair) {
                    replaced.push(pair);
                }
            }
        }
        upsert(sink, dir, &breakdown_spec(part), &rows, &replaced)?;
    }

    let mut day_rows = Vec::new();
    for s in snaps {
        for d in &s.days {
            let mut r = Row::new();
            put(&mut r, "Tarih", date(&d.date));
            r.insert("Platform".into(), json!(s.platform.label()));
            put(&mut r, "İzlenme", u(d.views));
            put(&mut r, "İzlenme süresi (dk)", f(d.minutes));
            put(&mut r, "Takipçi", u(d.followers));
            put(&mut r, "Yeni takipçi", u(d.new_followers));
            put(&mut r, "Kaybedilen", u(d.lost_followers));
            put(&mut r, "Profil ziyareti", u(d.profile_views));
            put(&mut r, "Erişim", u(d.reach));
            put(&mut r, "Beğeni", u(d.likes));
            put(&mut r, "Yorum", u(d.comments));
            put(&mut r, "Paylaşım", u(d.shares));
            put(&mut r, "Gelir ($)", money(d.revenue));
            day_rows.push(r);
        }
    }
    upsert(sink, dir, &daily_spec(), &day_rows, &[])?;

    let mut ret_rows = Vec::new();
    for s in snaps {
        for rt in &s.retention {
            let mut r = Row::new();
            r.insert("Platform".into(), json!(s.platform.label()));
            r.insert("Başlık".into(), json!(rt.title));
            put(&mut r, "Tarih", date(&rt.date));
            for (c, p) in RETENTION_COLS.iter().zip(&rt.points) {
                put(&mut r, c, f(*p));
            }
            put(
                &mut r,
                "Benzerlerine göre",
                rt.relative.map(|x| json!((x * 100.0).round() / 100.0)),
            );
            r.insert("Link".into(), json!(rt.url));
            ret_rows.push(r);
        }
    }
    upsert(sink, dir, &retention_spec(), &ret_rows, &[])?;

    let mut story_rows = Vec::new();
    for s in snaps {
        for st in &s.stories {
            let mut r = Row::new();
            put(&mut r, "Tarih", date(&st.date));
            r.insert("Tür".into(), json!(st.kind));
            put(&mut r, "İzlenme", u(st.views));
            put(&mut r, "Erişim", u(st.reach));
            put(&mut r, "Yanıt", u(st.replies));
            put(&mut r, "Paylaşım", u(st.shares));
            put(&mut r, "Etkileşim", u(st.interactions));
            put(&mut r, "Takip", u(st.follows));
            put(&mut r, "Profil ziyareti", u(st.profile_visits));
            put(&mut r, "İleri dokunma", u(st.tap_forward));
            put(&mut r, "Geri dokunma", u(st.tap_back));
            put(&mut r, "Çıkış", u(st.tap_exit));
            put(&mut r, "Sonraki hesap", u(st.swipe_forward));
            r.insert("Link".into(), json!(st.url));
            story_rows.push(r);
        }
    }
    upsert(sink, dir, &stories_spec(), &story_rows, &[])?;
    Ok(())
}

/// The note's content with `rows` merged into the spec's table (created when missing).
fn merge(
    content: Option<&str>,
    spec: &Spec,
    rows: &[Row],
    replace: &[(&str, &str)],
) -> Result<String> {
    let fresh = || -> Result<Table> {
        Table::new(
            Some(spec.id),
            &Value::Array(spec.columns.clone()),
            &json!([]),
        )
        .map_err(|e| anyhow!(e))
    };
    let mut content = match content {
        Some(c) => c.to_string(),
        None => {
            let t = fresh()?;
            format!(
                "# {}\n\n{}\n\n{}\n{}",
                spec.title,
                spec.intro,
                t.to_markdown(),
                spec.after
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
    if spec.replace
        && !replace.is_empty()
        && let Some(pi) = t.header.iter().position(|h| h == "Platform")
        && let Some(ki) = t.header.iter().position(|h| h == "Tür")
    {
        t.rows.retain(|r| {
            let cell = |i: usize| r.get(i).map(|c| c.trim()).unwrap_or("");
            !replace.contains(&(cell(pi), cell(ki)))
        });
    }
    let key_i: Vec<usize> = spec
        .key
        .iter()
        .map(|k| {
            t.header
                .iter()
                .position(|h| h == k)
                .ok_or_else(|| anyhow!("no {k} column"))
        })
        .collect::<Result<_>>()?;
    let cell_key = |r: &Vec<String>| -> String {
        key_i
            .iter()
            .map(|&i| {
                r.get(i)
                    .map(|c| c.replace("\\|", "|").trim().to_string())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join("\u{1f}")
    };
    let mut by_key: HashMap<String, usize> = t
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (cell_key(r), i))
        .collect();
    for r in rows {
        let parts: Vec<String> = spec
            .key
            .iter()
            .map(|k| {
                r.get(*k)
                    .map(|v| {
                        v.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| v.to_string())
                    })
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            })
            .collect();
        if parts.iter().any(|p| p.is_empty()) {
            continue;
        }
        let k = parts.join("\u{1f}");
        match by_key.get(&k) {
            Some(&i) => t.apply(&json!({"op": "set", "row": i, "values": r})),
            None => {
                by_key.insert(k, t.rows.len());
                t.apply(&json!({"op": "add_row", "values": r}))
            }
        }
        .map_err(|e| anyhow!("{}: {e}", spec.file))?;
    }
    if let Some(days) = spec.keep_days
        && let Some(di) = t.header.iter().position(|h| h == "Tarih")
    {
        let cutoff = chrono::Local::now().date_naive() - chrono::Duration::days(days);
        t.rows.retain(|r| {
            r.get(di)
                .and_then(|c| chrono::NaiveDate::parse_from_str(c.trim(), "%Y-%m-%d").ok())
                .is_none_or(|d| d >= cutoff)
        });
    }
    if let Some((by, desc)) = spec.sort {
        t.apply(&json!({"op": "sort", "by": by, "desc": desc}))
            .map_err(|e| anyhow!(e))?;
    }
    Ok(tables::splice(&content, t.start, t.end, &t.to_markdown()))
}

fn upsert(
    sink: &dyn Sink,
    dir: &str,
    spec: &Spec,
    rows: &[Row],
    replace: &[(&str, &str)],
) -> Result<()> {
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
        let current = sink.read(&path)?;
        let text = current.as_ref().map(|(t, _)| t.as_str());
        let updated = merge(text, spec, rows, replace)?;
        if text == Some(updated.as_str()) {
            return Ok(());
        }
        let hash = current.as_ref().map(|(_, h)| h.as_str());
        match sink.write(&path, &updated, hash)? {
            Written::Ok => return Ok(()),
            Written::Conflict if attempt == 0 => continue,
            Written::Conflict => {
                return Err(anyhow!("{path}: changed while writing; next run retries"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Account, Video};
    use super::*;

    fn local(p: &std::path::Path) -> crate::sink::Local {
        crate::sink::Local::open(p, p.join(".tidecrab")).unwrap()
    }

    fn snap(views: u64) -> Snapshot {
        let mut s = Snapshot::new(
            Platform::YouTube,
            Account {
                name: "shabyous".into(),
                url: "https://www.youtube.com/@shabyous".into(),
                followers: Some(120),
                total_views: Some(5000),
                items: Some(2),
                ..Default::default()
            },
        );
        s.videos = vec![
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
        ];
        s
    }

    #[test]
    fn creates_then_updates_in_place_and_keeps_user_columns() {
        let spec = videos_spec();
        let rows = |s: &Snapshot| {
            let d = tempfile::tempdir().unwrap();
            let sink = local(d.path());
            write(&sink, "Sosyal", std::slice::from_ref(s)).unwrap();
            sink.read("Sosyal/Videolar.md").unwrap().unwrap().0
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
        let merged = merge(
            Some(&edited),
            &spec,
            &{
                let mut r = Row::new();
                r.insert("Link".into(), json!("https://youtu.be/a"));
                r.insert("İzlenme".into(), json!(250));
                vec![r]
            },
            &[],
        )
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
        assert_eq!(merge(Some(&merged), &spec, &[], &[]).unwrap(), merged);
    }

    #[test]
    fn history_is_one_row_per_day() {
        let d = tempfile::tempdir().unwrap();
        let sink = local(d.path());
        write(&sink, "Sosyal", &[snap(1)]).unwrap();
        write(&sink, "Sosyal", &[snap(2)]).unwrap();
        let h = sink.read("Sosyal/Geçmiş.md").unwrap().unwrap().0;
        let t = tables::pick(&tables::find(&h), Some("gecmis"))
            .unwrap()
            .clone();
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0][1], "120");
        let acc = sink.read("Sosyal/Hesaplar.md").unwrap().unwrap().0;
        assert!(acc.contains("shabyous"));
    }

    #[test]
    fn odd_dates_are_left_out_not_fatal() {
        assert_eq!(date("2026-12-19"), Some(json!("2026-12-19")));
        assert_eq!(date("20261219"), None);
        assert_eq!(date(""), None);
        let mut r = Row::new();
        r.insert("Tarih".into(), json!("2026-12-19"));
        r.insert("Platform".into(), json!("TikTok"));
        let mut bad = Row::new();
        put(&mut bad, "Tarih", date("19.12.2026"));
        bad.insert("Platform".into(), json!("TikTok"));
        let out = merge(None, &daily_spec(), &[r, bad], &[]).unwrap();
        let t = tables::pick(&tables::find(&out), Some("gunluk"))
            .unwrap()
            .clone();
        assert_eq!(t.rows.len(), 1);
    }

    #[test]
    fn breakdowns_replace_only_the_kinds_fetched() {
        let spec = breakdown_spec(Part::Audience);
        let row = |p: &str, k: &str, v: &str| {
            let mut r = Row::new();
            r.insert("Platform".into(), json!(p));
            r.insert("Tür".into(), json!(k));
            r.insert("Değer".into(), json!(v));
            r
        };
        let first = merge(
            None,
            &spec,
            &[row("YouTube", "Ülke", "TR"), row("YouTube", "Cihaz", "TV")],
            &[("YouTube", "Ülke"), ("YouTube", "Cihaz")],
        )
        .unwrap();
        // This run only had devices: countries stay, the old device goes.
        let second = merge(
            Some(&first),
            &spec,
            &[row("YouTube", "Cihaz", "Telefon")],
            &[("YouTube", "Cihaz")],
        )
        .unwrap();
        let t = tables::pick(&tables::find(&second), Some("kitle"))
            .unwrap()
            .clone();
        let vals: Vec<&str> = t.rows.iter().map(|r| r[2].as_str()).collect();
        assert_eq!(vals.len(), 2);
        assert!(vals.contains(&"TR") && vals.contains(&"Telefon"));
    }

    #[test]
    fn old_story_rows_are_dropped() {
        let mut old = Row::new();
        old.insert("Tarih".into(), json!("2020-01-01"));
        old.insert(
            "Link".into(),
            json!("https://www.instagram.com/stories/a/1/"),
        );
        let mut new = Row::new();
        put(&mut new, "Tarih", date(&super::super::today()));
        new.insert(
            "Link".into(),
            json!("https://www.instagram.com/stories/a/2/"),
        );
        let out = merge(None, &stories_spec(), &[old, new], &[]).unwrap();
        let t = tables::pick(&tables::find(&out), Some("hikayeler"))
            .unwrap()
            .clone();
        assert_eq!(t.rows.len(), 1);
    }
}
