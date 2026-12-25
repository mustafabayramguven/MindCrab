//! Smart tables: plain Markdown pipe tables with an optional schema comment
//! right above them, so they stay readable in Obsidian and any editor:
//!
//! ```text
//! <!-- mindcrab-table {"id":"videos","columns":{"Status":{"type":"select","options":[{"name":"Idea","color":"gray"}]}}} -->
//! | Video | Status |
//! | --- | --- |
//! | SCP-173 | Idea |
//! ```
//!
//! Column types: text, number, select, multi, checkbox, date, rating, url, person.

use serde::Serialize;
use serde_json::{Map, Value, json};

pub const MARKER: &str = "mindcrab-table";
pub const COLORS: &[&str] = &[
    "gray", "blue", "green", "yellow", "orange", "red", "purple", "pink", "teal", "brown",
];
pub const TYPES: &[&str] = &[
    "text", "number", "select", "multi", "checkbox", "date", "rating", "url", "person",
];

/// Most stars a rating column can have.
const MAX_RATING: i64 = 20;

#[derive(Debug, Clone, Serialize)]
pub struct Table {
    /// Position among the tables of the note (0-based).
    pub index: usize,
    pub id: Option<String>,
    /// Schema object (`{"id":…, "columns":{name: {type, options, max}}}`), `{}` without one.
    pub schema: Value,
    /// First line of the table block (the schema comment when there is one), 0-based.
    pub start: usize,
    /// One past the last table line.
    pub end: usize,
    pub header: Vec<String>,
    pub align: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

fn is_fence(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.starts_with("```") {
        Some("```")
    } else if t.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

fn is_delim(line: &str) -> bool {
    let t = line.trim();
    if !t.contains('-') || !t.contains('|') && !t.starts_with('-') && !t.starts_with(':') {
        return false;
    }
    let cells = split_row(t);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            !c.is_empty() && c.trim_matches(':').chars().all(|ch| ch == '-') && c.contains('-')
        })
}

/// Splits a table row into cells; `\|` stays inside a cell (and is kept escaped). As in
/// GitHub Markdown a bare `|` always ends the cell, also between backticks: one stray
/// backtick in a title would otherwise swallow the columns after it.
pub fn split_row(line: &str) -> Vec<String> {
    let mut t = line.trim();
    if let Some(s) = t.strip_prefix('|') {
        t = s;
    }
    if t.ends_with('|') && !t.ends_with("\\|") {
        t = &t[..t.len() - 1];
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push_str("\\|");
                chars.next();
            }
            '|' => {
                cells.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

fn parse_schema(line: &str) -> Option<Value> {
    let t = line.trim();
    let inner = t.strip_prefix("<!--")?.strip_suffix("-->")?.trim();
    let json = inner.strip_prefix(MARKER)?.trim();
    let v: Value = if json.is_empty() {
        json!({})
    } else {
        serde_json::from_str(json).ok()?
    };
    v.is_object().then_some(v)
}

/// All pipe tables of a note, outside code blocks.
pub fn find(content: &str) -> Vec<Table> {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(f) = fence {
            if line.trim_start().starts_with(f) {
                fence = None;
            }
            i += 1;
            continue;
        }
        if let Some(f) = is_fence(line) {
            fence = Some(f);
            i += 1;
            continue;
        }
        if line.contains('|') && i + 1 < lines.len() && is_delim(lines[i + 1]) {
            let header = split_row(line);
            let align = split_row(lines[i + 1])
                .iter()
                .map(|c| {
                    let c = c.trim();
                    match (c.starts_with(':'), c.ends_with(':')) {
                        (true, true) => "center",
                        (false, true) => "right",
                        (true, false) => "left",
                        _ => "",
                    }
                    .to_string()
                })
                .collect();
            let mut j = i + 2;
            let mut rows = Vec::new();
            while j < lines.len() && lines[j].contains('|') && !lines[j].trim().is_empty() {
                let mut r = split_row(lines[j]);
                r.resize(header.len(), String::new());
                rows.push(r);
                j += 1;
            }
            let (start, schema) = match i.checked_sub(1).and_then(|p| parse_schema(lines[p])) {
                Some(s) => (i - 1, s),
                None => (i, json!({})),
            };
            let id = schema["id"].as_str().map(str::to_string);
            out.push(Table {
                index: out.len(),
                id,
                schema,
                start,
                end: j,
                header,
                align,
                rows,
            });
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Picks a table by id, by position ("0", "1", …) or the only/first one.
pub fn pick<'a>(tables: &'a [Table], which: Option<&str>) -> Result<&'a Table, String> {
    if tables.is_empty() {
        return Err("this note has no table".into());
    }
    match which.map(str::trim).filter(|w| !w.is_empty()) {
        None => Ok(&tables[0]),
        Some(w) => tables
            .iter()
            .find(|t| t.id.as_deref() == Some(w))
            .or_else(|| w.parse::<usize>().ok().and_then(|n| tables.get(n)))
            .ok_or_else(|| {
                let ids: Vec<String> = tables
                    .iter()
                    .map(|t| t.id.clone().unwrap_or_else(|| t.index.to_string()))
                    .collect();
                format!("no table '{w}' (tables: {})", ids.join(", "))
            }),
    }
}

impl Table {
    pub fn col_type(&self, col: &str) -> &str {
        self.schema["columns"][col]["type"]
            .as_str()
            .filter(|t| TYPES.contains(t))
            .unwrap_or("text")
    }

    /// Highest value of a rating column.
    fn rating_max(&self, col: &str) -> i64 {
        self.schema["columns"][col]["max"]
            .as_i64()
            .unwrap_or(5)
            .clamp(1, MAX_RATING)
    }

    fn col_index(&self, col: &str) -> Result<usize, String> {
        self.header
            .iter()
            .position(|h| h == col)
            .or_else(|| {
                let f = col.to_lowercase();
                self.header.iter().position(|h| h.to_lowercase() == f)
            })
            .or_else(|| col.parse::<usize>().ok().filter(|n| *n < self.header.len()))
            .ok_or_else(|| format!("no column '{col}' (columns: {})", self.header.join(", ")))
    }

    /// Typed value of a cell, for JSON output.
    pub fn typed(&self, col: &str, raw: &str) -> Value {
        let raw = raw.replace("\\|", "|");
        match self.col_type(col) {
            "checkbox" => Value::Bool(matches!(
                raw.trim(),
                "[x]" | "[X]" | "x" | "X" | "✓" | "✅" | "true" | "yes"
            )),
            "number" => raw
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .and_then(|n| {
                    if n.fract() == 0.0 && n.abs() < 9e15 {
                        Some(json!(n as i64))
                    } else {
                        serde_json::Number::from_f64(n).map(Value::Number)
                    }
                })
                .unwrap_or(if raw.trim().is_empty() {
                    Value::Null
                } else {
                    Value::String(raw)
                }),
            "rating" => {
                let t = raw.trim();
                let n = t
                    .parse::<i64>()
                    .unwrap_or_else(|_| t.matches('★').count() as i64);
                json!(n)
            }
            "multi" => Value::Array(
                raw.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.into()))
                    .collect(),
            ),
            _ if raw.trim().is_empty() => Value::Null,
            _ => Value::String(raw),
        }
    }

    pub fn to_json(&self) -> Value {
        let cols: Vec<Value> = self
            .header
            .iter()
            .map(|h| {
                let mut c = self.schema["columns"][h].clone();
                if !c.is_object() {
                    c = json!({});
                }
                c["name"] = json!(h);
                c["type"] = json!(self.col_type(h));
                if c.get("max").is_some() {
                    c["max"] = json!(self.rating_max(h));
                }
                c
            })
            .collect();
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|r| {
                let mut m = Map::new();
                for (h, v) in self.header.iter().zip(r) {
                    m.insert(h.clone(), self.typed(h, v));
                }
                Value::Object(m)
            })
            .collect();
        json!({"index": self.index, "id": self.id, "columns": cols, "rows": rows})
    }

    /// Normalises a value written into a typed column. Unknown select options are added.
    fn cell_text(&mut self, col: &str, v: &Value) -> Result<String, String> {
        let s = match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::Array(a) => a
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| x.to_string())
                })
                .collect::<Vec<_>>()
                .join(", "),
            Value::Object(_) => return Err(format!("{col}: objects can't go in a cell")),
        };
        let s = s.replace(['\n', '\r'], " ");
        let out = match self.col_type(col) {
            "checkbox" => {
                let on = matches!(
                    s.trim().to_lowercase().as_str(),
                    "true" | "1" | "x" | "[x]" | "yes" | "evet" | "✓" | "✅" | "done"
                );
                if on { "[x]" } else { "[ ]" }.to_string()
            }
            "number" if !s.trim().is_empty() => {
                s.trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| format!("{col}: '{s}' is not a number"))?;
                s.trim().to_string()
            }
            "rating" => {
                let t = s.trim();
                let n = if t.is_empty() {
                    0
                } else {
                    t.parse::<i64>()
                        .ok()
                        .or_else(|| Some(t.matches('★').count() as i64))
                        .unwrap_or(0)
                };
                n.clamp(0, self.rating_max(col)).to_string()
            }
            "date" if !s.trim().is_empty() => {
                let t = s.trim();
                if chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").is_err() {
                    return Err(format!("{col}: dates are YYYY-MM-DD, got '{t}'"));
                }
                t.to_string()
            }
            "select" => {
                self.ensure_option(col, s.trim());
                s.trim().to_string()
            }
            "multi" => {
                let parts: Vec<String> = s
                    .split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect();
                for p in &parts {
                    self.ensure_option(col, p);
                }
                parts.join(", ")
            }
            "person" => {
                let t = s.trim();
                if t.is_empty() || t.starts_with("[[") || t.starts_with('@') {
                    t.to_string()
                } else {
                    format!("[[{t}]]")
                }
            }
            _ => s.trim().to_string(),
        };
        Ok(out.replace('|', "\\|").replace("\\\\|", "\\|"))
    }

    fn ensure_option(&mut self, col: &str, name: &str) {
        if name.is_empty() {
            return;
        }
        let cols = &mut self.schema["columns"];
        if !cols.is_object() {
            *cols = json!({});
        }
        let c = &mut cols[col];
        if !c["options"].is_array() {
            c["options"] = json!([]);
        }
        let opts = c["options"].as_array_mut().expect("array");
        if opts.iter().any(|o| o["name"] == name) {
            return;
        }
        let color = COLORS[opts.len() % COLORS.len()];
        opts.push(json!({"name": name, "color": color}));
    }

    fn row_values(&mut self, values: &Value) -> Result<Vec<String>, String> {
        let mut row = vec![String::new(); self.header.len()];
        match values {
            Value::Object(m) => {
                for (k, v) in m {
                    let i = self.col_index(k)?;
                    let name = self.header[i].clone();
                    row[i] = self.cell_text(&name, v)?;
                }
            }
            Value::Array(a) => {
                for (i, v) in a.iter().enumerate().take(self.header.len()) {
                    let name = self.header[i].clone();
                    row[i] = self.cell_text(&name, v)?;
                }
            }
            _ => return Err("row values must be an object {column: value} or a list".into()),
        }
        Ok(row)
    }

    fn row_index(&self, r: &Value) -> Result<usize, String> {
        if let Some(n) = r.as_u64() {
            let n = n as usize;
            return if n < self.rows.len() {
                Ok(n)
            } else {
                Err(format!("row {n} out of range (0..{})", self.rows.len()))
            };
        }
        // {"Column": "value"} or a string matched against the first column.
        let (col, want) = match r {
            Value::String(s) => (0, s.clone()),
            Value::Object(m) if m.len() == 1 => {
                let (k, v) = m.iter().next().expect("one");
                (
                    self.col_index(k)?,
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| v.to_string()),
                )
            }
            _ => {
                return Err(
                    "row: give a 0-based index, a first-column value or {column: value}".into(),
                );
            }
        };
        let hits: Vec<usize> = (0..self.rows.len())
            .filter(|&i| self.rows[i][col].replace("\\|", "|").trim() == want.trim())
            .collect();
        match hits.len() {
            1 => Ok(hits[0]),
            0 => Err(format!("no row where {} is '{want}'", self.header[col])),
            n => Err(format!("{n} rows match '{want}'; use the row index")),
        }
    }

    /// Applies one operation (see the `update_table` MCP tool).
    pub fn apply(&mut self, op: &Value) -> Result<(), String> {
        let kind = op["op"].as_str().unwrap_or("");
        match kind {
            "set" => {
                let r = self.row_index(&op["row"])?;
                let vals = op["values"]
                    .as_object()
                    .ok_or("set needs values {column: value}")?;
                for (k, v) in vals.clone() {
                    let i = self.col_index(&k)?;
                    let name = self.header[i].clone();
                    self.rows[r][i] = self.cell_text(&name, &v)?;
                }
            }
            "add_row" => {
                let row = self.row_values(&op["values"])?;
                match op["at"].as_u64() {
                    Some(at) if (at as usize) <= self.rows.len() => {
                        self.rows.insert(at as usize, row)
                    }
                    _ => self.rows.push(row),
                }
            }
            "delete_row" => {
                let r = self.row_index(&op["row"])?;
                self.rows.remove(r);
            }
            "move_row" => {
                let r = self.row_index(&op["row"])?;
                let to = op["to"].as_u64().ok_or("move_row needs to")? as usize;
                let row = self.rows.remove(r);
                self.rows.insert(to.min(self.rows.len()), row);
            }
            "add_column" => {
                let name = op["name"].as_str().ok_or("add_column needs name")?.trim();
                if name.is_empty() || name.contains('|') {
                    return Err("bad column name".into());
                }
                if self.header.iter().any(|h| h == name) {
                    return Err(format!("column '{name}' exists"));
                }
                let ty = op["type"].as_str().unwrap_or("text");
                self.set_col_type(name, ty, op.get("options"))?;
                self.header.push(name.to_string());
                self.align.push(String::new());
                for r in &mut self.rows {
                    r.push(String::new());
                }
            }
            "set_column" => {
                let i = self.col_index(op["name"].as_str().ok_or("set_column needs name")?)?;
                let mut name = self.header[i].clone();
                if let Some(new) = op["rename"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if new.contains('|') || self.header.iter().any(|h| h == new) {
                        return Err(format!("can't rename to '{new}'"));
                    }
                    if let Some(c) = self.schema["columns"]
                        .as_object_mut()
                        .and_then(|m| m.remove(&name))
                    {
                        self.schema["columns"][new] = c;
                    }
                    self.header[i] = new.to_string();
                    name = new.to_string();
                }
                if let Some(ty) = op["type"].as_str() {
                    self.set_col_type(&name, ty, op.get("options"))?;
                } else if let Some(o) = op.get("options") {
                    let ty = self.col_type(&name).to_string();
                    self.set_col_type(&name, &ty, Some(o))?;
                }
            }
            "delete_column" => {
                let i = self.col_index(op["name"].as_str().ok_or("delete_column needs name")?)?;
                let name = self.header.remove(i);
                self.align.remove(i.min(self.align.len().saturating_sub(1)));
                for r in &mut self.rows {
                    r.remove(i);
                }
                if let Some(m) = self.schema["columns"].as_object_mut() {
                    m.remove(&name);
                }
            }
            "sort" => {
                let i = self.col_index(op["by"].as_str().ok_or("sort needs by")?)?;
                let desc = op["desc"].as_bool().unwrap_or(false);
                let ty = self.col_type(&self.header[i]).to_string();
                let opts: Vec<String> = self.schema["columns"][&self.header[i]]["options"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|o| o["name"].as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                self.rows.sort_by(|a, b| {
                    let o = compare(&ty, &opts, &a[i], &b[i]);
                    if desc { o.reverse() } else { o }
                });
            }
            "" => return Err("each operation needs \"op\"".into()),
            other => return Err(format!("unknown op '{other}'")),
        }
        Ok(())
    }

    fn set_col_type(
        &mut self,
        name: &str,
        ty: &str,
        options: Option<&Value>,
    ) -> Result<(), String> {
        if !TYPES.contains(&ty) {
            return Err(format!("unknown column type '{ty}' ({})", TYPES.join(", ")));
        }
        if !self.schema["columns"].is_object() {
            self.schema["columns"] = json!({});
        }
        let c = &mut self.schema["columns"][name];
        if !c.is_object() {
            *c = json!({});
        }
        c["type"] = json!(ty);
        if let Some(Value::Array(a)) = options {
            let opts: Vec<Value> = a
                .iter()
                .enumerate()
                .filter_map(|(i, o)| match o {
                    Value::String(s) => Some(json!({"name": s, "color": COLORS[i % COLORS.len()]})),
                    Value::Object(_) if o["name"].is_string() => {
                        let mut o = o.clone();
                        if !o["color"].as_str().is_some_and(|c| COLORS.contains(&c)) {
                            o["color"] = json!(COLORS[i % COLORS.len()]);
                        }
                        Some(o)
                    }
                    _ => None,
                })
                .collect();
            c["options"] = Value::Array(opts);
        }
        if ty == "text"
            && let Some(m) = self.schema["columns"].as_object_mut()
        {
            m.remove(name);
        }
        Ok(())
    }

    /// The table as Markdown lines (schema comment first, when there is one).
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let has_schema = self.schema.as_object().is_some_and(|m| {
            m.get("id").is_some_and(|v| !v.is_null())
                || m.get("columns")
                    .and_then(Value::as_object)
                    .is_some_and(|c| !c.is_empty())
        });
        if has_schema {
            let mut s = self.schema.clone();
            if s["columns"].as_object().is_some_and(|c| c.is_empty()) {
                s.as_object_mut().expect("obj").remove("columns");
            }
            out.push_str(&format!("<!-- {MARKER} {} -->\n", s));
        }
        let row = |cells: &[String]| {
            let mut l = String::from("|");
            for c in cells {
                l.push(' ');
                l.push_str(c);
                l.push_str(" |");
            }
            l
        };
        out.push_str(&row(&self.header));
        out.push('\n');
        let delim: Vec<String> = (0..self.header.len())
            .map(|i| match self.align.get(i).map(String::as_str) {
                Some("center") => ":---:".into(),
                Some("right") => "---:".into(),
                Some("left") => ":---".into(),
                _ => "---".into(),
            })
            .collect();
        out.push_str(&row(&delim));
        for r in &self.rows {
            out.push('\n');
            out.push_str(&row(r));
        }
        out
    }

    /// A new table from column specs and rows.
    pub fn new(id: Option<&str>, columns: &Value, rows: &Value) -> Result<Table, String> {
        let cols = columns.as_array().ok_or("columns must be a list")?;
        if cols.is_empty() {
            return Err("a table needs at least one column".into());
        }
        let mut t = Table {
            index: 0,
            id: id.map(str::to_string),
            schema: match id {
                Some(id) => json!({"id": id}),
                None => json!({}),
            },
            start: 0,
            end: 0,
            header: Vec::new(),
            align: Vec::new(),
            rows: Vec::new(),
        };
        for c in cols {
            let (name, ty, opts) = match c {
                Value::String(s) => (s.as_str(), "text", None),
                Value::Object(_) => (
                    c["name"].as_str().ok_or("each column needs a name")?,
                    c["type"].as_str().unwrap_or("text"),
                    c.get("options"),
                ),
                _ => return Err("columns are names or {name, type, options}".into()),
            };
            t.apply(&json!({"op": "add_column", "name": name, "type": ty, "options": opts}))?;
        }
        if let Some(rs) = rows.as_array() {
            for r in rs {
                t.apply(&json!({"op": "add_row", "values": r}))?;
            }
        }
        Ok(t)
    }
}

fn compare(ty: &str, opts: &[String], a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    // Empty cells always sort last.
    match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {}
    }
    match ty {
        "number" | "rating" => {
            let p = |s: &str| s.trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
            p(a).partial_cmp(&p(b)).unwrap_or(Ordering::Equal)
        }
        "select" => {
            let pos = |s: &str| {
                opts.iter()
                    .position(|o| o == s.trim())
                    .unwrap_or(usize::MAX)
            };
            pos(a).cmp(&pos(b))
        }
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// Replaces lines `start..end` of `content` with `with` (which may span lines).
pub fn splice(content: &str, start: usize, end: usize, with: &str) -> String {
    let lines: Vec<&str> = content.split('\n').collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    out.extend_from_slice(&lines[..start.min(lines.len())]);
    if !with.is_empty() {
        out.extend(with.split('\n'));
    }
    if end < lines.len() {
        out.extend_from_slice(&lines[end..]);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# Videos\n\n<!-- mindcrab-table {\"id\":\"v\",\"columns\":{\"Status\":{\"type\":\"select\",\"options\":[{\"name\":\"Idea\",\"color\":\"gray\"},{\"name\":\"Live\",\"color\":\"green\"}]},\"Done\":{\"type\":\"checkbox\"}}} -->\n| Video | Status | Done |\n|---|---|---|\n| SCP-173 | Live | [x] |\n| a \\| b | Idea | [ ] |\n\nafter\n\n```\n| not | table |\n|---|---|\n```\n";

    #[test]
    fn a_stray_backtick_keeps_the_columns() {
        let t = &find("| Ad | Link |\n| --- | --- |\n| it`s | https://x |\n")[0];
        assert_eq!(t.rows[0], ["it`s", "https://x"]);
        let mut t = Table::new(None, &json!(["Ad", "Link"]), &json!([["a`b|c", "u"]])).unwrap();
        let again = &find(&t.to_markdown())[0];
        assert_eq!(again.rows, t.rows);
        assert_eq!(again.typed("Ad", &again.rows[0][0]), "a`b|c");
        t.schema = json!({"columns": {"Ad": {"type": "x\"><img>"}, "Link": {"type": "rating", "max": -3}}});
        let j = t.to_json();
        assert_eq!(j["columns"][0]["type"], "text");
        assert_eq!(j["columns"][1]["max"], 1);
        assert_eq!(t.cell_text("Link", &json!(9)).unwrap(), "1");
    }

    #[test]
    fn parse_typed() {
        let t = find(NOTE);
        assert_eq!(t.len(), 1);
        let t = &t[0];
        assert_eq!(t.id.as_deref(), Some("v"));
        assert_eq!((t.start, t.end), (2, 7));
        assert_eq!(t.rows[1][0], "a \\| b");
        let j = t.to_json();
        assert_eq!(j["rows"][0]["Done"], true);
        assert_eq!(j["rows"][1]["Video"], "a | b");
        assert_eq!(j["columns"][1]["type"], "select");
    }

    #[test]
    fn ops_roundtrip() {
        let mut t = find(NOTE).remove(0);
        t.apply(&json!({"op":"set","row":"SCP-173","values":{"Status":"Editing","Done":false}}))
            .unwrap();
        t.apply(&json!({"op":"add_row","values":{"Video":"SCP-096","Status":"Idea"}}))
            .unwrap();
        t.apply(&json!({"op":"add_column","name":"Rating","type":"rating"}))
            .unwrap();
        t.apply(&json!({"op":"set","row":2,"values":{"Rating":7}}))
            .unwrap();
        assert!(
            t.apply(&json!({"op":"add_column","name":"When","type":"date"}))
                .is_ok()
        );
        assert!(
            t.apply(&json!({"op":"set","row":0,"values":{"When":"tomorrow"}}))
                .is_err()
        );
        t.apply(&json!({"op":"sort","by":"Status"})).unwrap();
        let md = t.to_markdown();
        let back = find(&md).remove(0);
        assert_eq!(back.rows.len(), 3);
        assert_eq!(back.rows[0][1], "Idea");
        assert_eq!(
            back.rows.iter().find(|r| r[0] == "SCP-096").unwrap()[3],
            "5"
        );
        let opts = back.schema["columns"]["Status"]["options"]
            .as_array()
            .unwrap();
        assert!(opts.iter().any(|o| o["name"] == "Editing"));
        let spliced = splice(NOTE, t.start, t.end, &md);
        assert!(spliced.contains("SCP-096") && spliced.ends_with("```\n"));
        assert_eq!(find(&spliced).len(), 1);
    }

    #[test]
    fn create_plain() {
        let t = Table::new(
            None,
            &json!(["A", {"name":"B","type":"number"}]),
            &json!([["x", 2]]),
        )
        .unwrap();
        let md = t.to_markdown();
        assert!(md.starts_with("<!-- mindcrab-table {\"columns\""));
        assert!(md.ends_with("| x | 2 |"));
        let plain = Table::new(None, &json!(["A"]), &json!([])).unwrap();
        assert!(plain.to_markdown().starts_with("| A |"));
    }
}
