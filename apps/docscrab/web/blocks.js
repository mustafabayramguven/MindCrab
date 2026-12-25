// Rich blocks shared by the live editor, the preview and public share pages:
// smart tables, charts, sandboxed HTML (designs/artifacts), URL embeds,
// callouts and date/mention chips. The table model mirrors src/tables.rs.

import { t, LANG } from "/i18n.js";

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
export const COLORS = ["gray", "blue", "green", "yellow", "orange", "red", "purple", "pink", "teal", "brown"];
export const TYPES = ["text", "number", "select", "multi", "checkbox", "date", "rating", "url", "person"];
export const TYPE_ICONS = { text: "notes", number: "tag", select: "radio_button_checked", multi: "label", checkbox: "check_box", date: "calendar_month", rating: "star", url: "link", person: "person" };
export const MARKER = "mindcrab-table";

let iconFn = (name) => `<span class="mi-fallback">${esc(name[0])}</span>`;
/** Lets the app pass its icon renderer (app.js has the SVG set). */
export function setIconRenderer(fn) { iconFn = fn; }
const I = (n) => `<i class="ico">${iconFn(n)}</i>`;

// ------------------------------------------------------------------ table model

export function splitRow(line) {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells = [];
  let cur = "";
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === "\\" && s[i + 1] === "|") { cur += "\\|"; i++; }
    else if (c === "|") { // also between backticks, as in GitHub Markdown and tables.rs
      cells.push(cur.trim());
      cur = "";
    }
    else cur += c;
  }
  cells.push(cur.trim());
  return cells;
}

function isDelim(line) {
  const s = line.trim();
  if (!s.includes("-") || (!s.includes("|") && !s.startsWith("-") && !s.startsWith(":"))) return false;
  const cells = splitRow(s);
  return cells.length > 0 && cells.every((c) => { c = c.trim(); return c && c.includes("-") && /^:?-+:?$/.test(c); });
}

function parseSchema(line) {
  const m = /^\s*<!--\s*mindcrab-table\s*(.*?)\s*-->\s*$/.exec(line || "");
  if (!m) return null;
  if (!m[1]) return {};
  try { const v = JSON.parse(m[1]); return v && typeof v === "object" && !Array.isArray(v) ? v : null; } catch { return null; }
}

/** All pipe tables of a note (line numbers are 0-based; `end` is exclusive). */
export function findTables(content) {
  const lines = content.split("\n");
  const out = [];
  let fence = null;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i], tl = line.trimStart();
    if (fence) { if (tl.startsWith(fence)) fence = null; continue; }
    if (tl.startsWith("```") || tl.startsWith("~~~")) { fence = tl.slice(0, 3); continue; }
    if (line.includes("|") && i + 1 < lines.length && isDelim(lines[i + 1])) {
      const header = splitRow(line);
      const align = splitRow(lines[i + 1]).map((c) => { c = c.trim(); const l = c.startsWith(":"), r = c.endsWith(":"); return l && r ? "center" : r ? "right" : l ? "left" : ""; });
      let j = i + 2;
      const rows = [];
      while (j < lines.length && lines[j].includes("|") && lines[j].trim()) {
        const r = splitRow(lines[j]);
        while (r.length < header.length) r.push("");
        rows.push(r.slice(0, header.length));
        j++;
      }
      const sch = i > 0 ? parseSchema(lines[i - 1]) : null;
      out.push({ index: out.length, id: sch?.id ?? null, schema: sch || {}, hasSchemaLine: !!sch, start: sch ? i - 1 : i, end: j, header, align, rows });
      i = j - 1;
    }
  }
  return out;
}

/** A column's type; anything unknown is text (it ends up in class names and lookups). */
export const colType = (tb, col) => { const ty = tb.schema?.columns?.[col]?.type; return TYPES.includes(ty) ? ty : "text"; };
/** Highest value of a rating column (tables.rs has the same limits). */
const ratingMax = (tb, col) => { const n = Math.trunc(Number(tb.schema?.columns?.[col]?.max ?? 5)); return Number.isFinite(n) ? Math.max(1, Math.min(20, n)) : 5; };
export const colOptions = (tb, col) => tb.schema?.columns?.[col]?.options || [];
const unesc = (s) => String(s ?? "").replace(/\\\|/g, "|");
const CHECKED = new Set(["[x]", "[X]", "x", "X", "✓", "✅", "true", "yes"]);

export function typed(tb, col, raw) {
  raw = unesc(raw);
  switch (colType(tb, col)) {
    case "checkbox": return CHECKED.has(raw.trim());
    case "number": { const n = parseFloat(raw.trim().replace(",", ".")); return raw.trim() === "" ? null : Number.isFinite(n) ? n : raw; }
    case "rating": { const s = raw.trim(); const n = parseInt(s, 10); return Number.isFinite(n) ? n : (s.match(/★/g) || []).length; }
    case "multi": return raw.split(",").map((x) => x.trim()).filter(Boolean);
    default: return raw.trim() === "" ? null : raw;
  }
}

function ensureOption(tb, col, name) {
  if (!name) return;
  tb.schema.columns ||= {};
  const c = (tb.schema.columns[col] ||= { type: "select" });
  c.options ||= [];
  if (!c.options.some((o) => o.name === name)) c.options.push({ name, color: COLORS[c.options.length % COLORS.length] });
}

/** Normalised Markdown text for a value written into a typed column. */
export function cellText(tb, col, v) {
  let s = Array.isArray(v) ? v.join(", ") : v === null || v === undefined ? "" : String(v);
  s = s.replace(/[\r\n]+/g, " ");
  let out;
  switch (colType(tb, col)) {
    case "checkbox": out = v === true || /^(true|1|x|\[x\]|yes|evet|✓|✅|done)$/i.test(s.trim()) ? "[x]" : "[ ]"; break;
    case "rating": { const max = ratingMax(tb, col); const n = parseInt(s, 10) || 0; out = String(Math.max(0, Math.min(max, n))); break; }
    case "select": out = s.trim(); ensureOption(tb, col, out); break;
    case "multi": { const parts = s.split(",").map((p) => p.trim()).filter(Boolean); parts.forEach((p) => ensureOption(tb, col, p)); out = parts.join(", "); break; }
    case "person": { const x = s.trim(); out = !x || x.startsWith("[[") || x.startsWith("@") ? x : `[[${x}]]`; break; }
    default: out = s.trim();
  }
  return out.replace(/(?<!\\)\|/g, "\\|");
}

export function cloneTable(tb) { return JSON.parse(JSON.stringify(tb)); }

export function setColumnType(tb, name, type, options) {
  tb.schema.columns ||= {};
  if (type === "text" && !options) { delete tb.schema.columns[name]; return; }
  const c = (tb.schema.columns[name] ||= {});
  c.type = type;
  if (options) c.options = options.map((o, i) => (typeof o === "string" ? { name: o, color: COLORS[i % COLORS.length] } : o));
  if ((type === "select" || type === "multi") && !c.options) {
    // Collect the values already in the column.
    const i = tb.header.indexOf(name);
    c.options = [];
    for (const r of tb.rows) for (const v of (type === "multi" ? unesc(r[i]).split(",") : [unesc(r[i])])) {
      const x = v.trim();
      if (x && !c.options.some((o) => o.name === x)) c.options.push({ name: x, color: COLORS[c.options.length % COLORS.length] });
    }
  }
  if (type === "checkbox") { const i = tb.header.indexOf(name); tb.rows.forEach((r) => { r[i] = CHECKED.has(unesc(r[i]).trim()) ? "[x]" : "[ ]"; }); }
}

export function sortRows(tb, col, desc) {
  const i = tb.header.indexOf(col), ty = colType(tb, col), opts = colOptions(tb, col).map((o) => o.name);
  const coll = new Intl.Collator(LANG, { numeric: true, sensitivity: "base" });
  tb.rows.sort((a, b) => {
    const A = unesc(a[i]).trim(), B = unesc(b[i]).trim();
    if (!A !== !B) return A ? -1 : 1;
    let o;
    if (ty === "number" || ty === "rating") o = (parseFloat(A.replace(",", ".")) || 0) - (parseFloat(B.replace(",", ".")) || 0);
    else if (ty === "select") o = (opts.indexOf(A) + 1 || 1e9) - (opts.indexOf(B) + 1 || 1e9);
    else o = coll.compare(A, B);
    return desc ? -o : o;
  });
}

export function tableToMarkdown(tb) {
  let out = "";
  const sch = { ...tb.schema };
  if (sch.columns && !Object.keys(sch.columns).length) delete sch.columns;
  if (sch.id === null) delete sch.id;
  if (Object.keys(sch).length) out += `<!-- ${MARKER} ${JSON.stringify(sch)} -->\n`;
  const row = (cells) => "| " + cells.map((c) => c || "").join(" | ") + " |";
  out += row(tb.header) + "\n";
  out += row(tb.header.map((_, i) => ({ center: ":---:", right: "---:", left: ":---" })[tb.align[i]] || "---"));
  for (const r of tb.rows) out += "\n" + row(r);
  return out.replace(/ {2}\|/g, " |").replace(/\| {2}/g, "| ");
}

/** Replaces lines [start, end) of `content` with `text`. */
export function spliceLines(content, start, end, text) {
  const lines = content.split("\n");
  lines.splice(start, end - start, ...(text === "" ? [] : text.split("\n")));
  return lines.join("\n");
}

export function newTableMarkdown() {
  const tb = { schema: { columns: { [t("tbl.status")]: { type: "select", options: [{ name: t("tbl.todo"), color: "gray" }, { name: t("tbl.doing"), color: "yellow" }, { name: t("tbl.done"), color: "green" }] }, [t("tbl.date")]: { type: "date" } } }, header: [t("tbl.name"), t("tbl.status"), t("tbl.date")], align: [], rows: [["", t("tbl.todo"), ""]] };
  return tableToMarkdown(tb);
}

// ------------------------------------------------------------------ popups

let openPop = null;
export function closePopup() { if (openPop) { openPop.remove(); openPop = null; document.removeEventListener("pointerdown", outside, true); } }
function outside(e) { if (openPop && !openPop.contains(e.target)) closePopup(); }
export function popup(anchor, el) {
  closePopup();
  el.classList.add("blk-pop");
  document.body.append(el);
  const r = anchor.getBoundingClientRect();
  const w = el.offsetWidth, h = el.offsetHeight;
  let x = Math.min(r.left, innerWidth - w - 8), y = r.bottom + 4;
  if (y + h > innerHeight - 8) y = Math.max(8, r.top - h - 4);
  el.style.left = Math.max(8, x) + "px";
  el.style.top = y + "px";
  openPop = el;
  setTimeout(() => document.addEventListener("pointerdown", outside, true));
  el.addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); closePopup(); } });
  return el;
}
function menuEl(items) {
  const m = document.createElement("div");
  m.className = "blk-menu";
  for (const it of items) {
    if (it === "-") { m.append(Object.assign(document.createElement("hr"))); continue; }
    const b = document.createElement("button");
    b.type = "button";
    b.className = it.danger ? "danger" : it.on ? "on" : "";
    b.innerHTML = `${it.icon ? I(it.icon) : ""}<span>${esc(it.label)}</span>${it.sub ? `<small>${esc(it.sub)}</small>` : ""}`;
    b.onclick = (e) => { e.stopPropagation(); if (!it.keep) closePopup(); it.run?.(b); };
    m.append(b);
  }
  return m;
}

const chip = (name, color) => `<span class="chip-o c-${COLORS.includes(color) ? color : "gray"}">${esc(name)}</span>`;

function fmtDate(s) {
  const d = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s || "");
  if (!d) return esc(s);
  const date = new Date(+d[1], d[2] - 1, +d[3]);
  return esc(date.toLocaleDateString(LANG, { day: "numeric", month: "short", year: date.getFullYear() === new Date().getFullYear() ? undefined : "numeric" }));
}

function inlineText(s, opts) {
  // Minimal inline rendering for cells: wikilinks, links, bold/italic, code.
  let h = esc(unesc(s));
  h = h.replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
    .replace(/(^|[^*])\*([^*]+)\*/g, "$1<i>$2</i>")
    .replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_, a, b) => `<a class="wikilink" data-note-name="${a}" href="#/find/${encodeURIComponent(a)}">${b || a}</a>`)
    .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noopener">$1</a>');
  if (opts?.link) h = h.replace(/(^|\s)(https?:\/\/[^\s<]+)/g, '$1<a href="$2" target="_blank" rel="noopener">$2</a>');
  return h;
}

// ------------------------------------------------------------------ smart table widget

/**
 * Renders an interactive table. `onChange(newTable)` receives a changed copy;
 * without it (read-only) nothing is editable.
 */
export function renderSmartTable(tb, { onChange, readonly } = {}) {
  const editable = !!onChange && !readonly;
  const root = document.createElement("div");
  root.className = "smart-tbl" + (editable ? " editable" : "");
  let filter = "", sort = null;
  const commit = (fn) => { const c = cloneTable(tb); fn(c); onChange(c); };

  const head = document.createElement("div");
  head.className = "smart-head";
  head.innerHTML = `${I("table")}<span class="smart-id">${esc(tb.schema?.id || t("tbl.table"))}</span><span class="smart-count">${tb.rows.length}</span><input class="smart-filter" type="search" placeholder="${esc(t("tbl.filter"))}">`;
  head.querySelector(".smart-filter").oninput = (e) => { filter = e.target.value.toLocaleLowerCase(LANG); draw(); };
  root.append(head);
  const scroller = document.createElement("div");
  scroller.className = "smart-scroll";
  const table = document.createElement("table");
  scroller.append(table);
  root.append(scroller);
  if (editable) {
    const add = document.createElement("button");
    add.type = "button";
    add.className = "smart-add-row";
    add.innerHTML = `${I("add")}<span>${esc(t("tbl.addRow"))}</span>`;
    add.onclick = () => commit((c) => c.rows.push(c.header.map((h) => (colType(c, h) === "checkbox" ? "[ ]" : ""))));
    root.append(add);
  }

  function headerMenu(th, col) {
    const ty = colType(tb, col);
    const items = [
      { icon: "arrow_upward", label: t("tbl.sortAsc"), run: () => { if (editable) commit((c) => sortRows(c, col, false)); else { sort = [col, false]; draw(); } } },
      { icon: "arrow_downward", label: t("tbl.sortDesc"), run: () => { if (editable) commit((c) => sortRows(c, col, true)); else { sort = [col, true]; draw(); } } },
    ];
    if (editable) {
      items.push("-",
        { icon: "edit", label: t("tbl.rename"), run: () => askText(th, col, (v) => { v = v.trim().replace(/\|/g, ""); if (!v || v === col || tb.header.includes(v)) return; commit((c) => { const i = c.header.indexOf(col); c.header[i] = v; if (c.schema.columns?.[col]) { c.schema.columns[v] = c.schema.columns[col]; delete c.schema.columns[col]; } }); }) },
        { icon: TYPE_ICONS[ty], label: t("tbl.type"), sub: t("tbl.t." + ty), keep: true, run: (b) => popup(b, menuEl(TYPES.map((x) => ({ icon: TYPE_ICONS[x], label: t("tbl.t." + x), on: x === ty, run: () => commit((c) => setColumnType(c, col, x)) })))) },
      );
      if (ty === "select" || ty === "multi") items.push({ icon: "palette", label: t("tbl.options"), run: () => optionsEditor(th, col) });
      items.push({ icon: "add", label: t("tbl.addCol"), run: () => addColumn(th, tb.header.indexOf(col) + 1) });
      items.push("-", { icon: "delete", label: t("tbl.deleteCol"), danger: true, run: () => commit((c) => { const i = c.header.indexOf(col); c.header.splice(i, 1); c.align.splice(i, 1); c.rows.forEach((r) => r.splice(i, 1)); delete c.schema.columns?.[col]; }) });
    }
    popup(th, menuEl(items));
  }

  function addColumn(anchor, at) {
    askText(anchor, "", (name) => {
      name = name.trim().replace(/\|/g, "");
      if (!name || tb.header.includes(name)) return;
      popup(anchor, menuEl(TYPES.map((x) => ({ icon: TYPE_ICONS[x], label: t("tbl.t." + x), run: () => commit((c) => { const i = at ?? c.header.length; c.header.splice(i, 0, name); c.align.splice(i, 0, ""); c.rows.forEach((r) => r.splice(i, 0, x === "checkbox" ? "[ ]" : "")); if (x !== "text") setColumnType(c, name, x, x === "select" || x === "multi" ? [] : undefined); }) }))));
    }, t("tbl.colName"));
  }

  function optionsEditor(anchor, col) {
    const box = document.createElement("div");
    box.className = "blk-options";
    const opts = colOptions(tb, col).map((o) => ({ ...o }));
    const list = document.createElement("div");
    const redraw = () => {
      list.innerHTML = "";
      opts.forEach((o, i) => {
        const row = document.createElement("div");
        row.className = "opt-row";
        row.innerHTML = `<input value="${esc(o.name)}"><span class="opt-colors">${COLORS.map((c) => `<button type="button" class="dot c-${c}${c === o.color ? " on" : ""}" data-c="${c}" title="${c}"></button>`).join("")}</span><button type="button" class="opt-del" title="${esc(t("action.delete"))}">${I("close")}</button>`;
        row.querySelector("input").oninput = (e) => { o.newName = e.target.value.trim(); };
        row.querySelectorAll(".dot").forEach((d) => (d.onclick = () => { o.color = d.dataset.c; redraw(); }));
        row.querySelector(".opt-del").onclick = () => { opts.splice(i, 1); redraw(); };
        list.append(row);
      });
    };
    redraw();
    const add = document.createElement("button");
    add.type = "button"; add.className = "blk-link"; add.innerHTML = `${I("add")} ${esc(t("tbl.addOption"))}`;
    add.onclick = () => { opts.push({ name: t("tbl.option") + " " + (opts.length + 1), color: COLORS[opts.length % COLORS.length] }); redraw(); list.querySelector(".opt-row:last-child input")?.select(); };
    const save = document.createElement("button");
    save.type = "button"; save.className = "btn filled small"; save.textContent = t("action.save");
    save.onclick = () => {
      closePopup();
      commit((c) => {
        const i = c.header.indexOf(col), multi = colType(c, col) === "multi";
        const renames = new Map(opts.filter((o) => o.newName && o.newName !== o.name).map((o) => [o.name, o.newName]));
        c.schema.columns[col].options = opts.map((o) => ({ name: (o.newName || o.name).replace(/[|,]/g, ""), color: o.color })).filter((o) => o.name);
        if (renames.size) c.rows.forEach((r) => {
          const vals = multi ? unesc(r[i]).split(",").map((x) => x.trim()) : [unesc(r[i]).trim()];
          r[i] = vals.map((v) => renames.get(v) || v).filter(Boolean).join(", ");
        });
      });
    };
    box.append(list, add, save);
    popup(anchor, box);
  }

  function askText(anchor, value, done, placeholder = "") {
    const box = document.createElement("form");
    box.className = "blk-ask";
    box.innerHTML = `<input value="${esc(value)}" placeholder="${esc(placeholder)}">`;
    box.onsubmit = (e) => { e.preventDefault(); const v = box.querySelector("input").value; closePopup(); done(v); };
    popup(anchor, box);
    const inp = box.querySelector("input");
    inp.focus(); inp.select();
  }

  function editCell(td, ri, col) {
    const ty = colType(tb, col), i = tb.header.indexOf(col), raw = tb.rows[ri][i];
    const set = (v) => commit((c) => { c.rows[ri][i] = cellText(c, col, v); });
    if (ty === "checkbox") return set(!typed(tb, col, raw));
    if (ty === "select" || ty === "multi") {
      const cur = new Set(ty === "multi" ? typed(tb, col, raw) : [unesc(raw).trim()].filter(Boolean));
      const box = document.createElement("div");
      box.className = "blk-select";
      box.innerHTML = `<input placeholder="${esc(t("tbl.findOrCreate"))}"><div class="opts"></div>`;
      const inp = box.querySelector("input"), list = box.querySelector(".opts");
      const draw = () => {
        const q = inp.value.trim().toLocaleLowerCase(LANG);
        const opts = colOptions(tb, col).filter((o) => !q || o.name.toLocaleLowerCase(LANG).includes(q));
        list.innerHTML = opts.map((o) => `<button type="button" data-v="${esc(o.name)}" class="${cur.has(o.name) ? "on" : ""}">${chip(o.name, o.color)}${cur.has(o.name) ? I("check") : ""}</button>`).join("")
          + (q && !colOptions(tb, col).some((o) => o.name.toLocaleLowerCase(LANG) === q) ? `<button type="button" data-new="1">${I("add")} ${esc(t("tbl.create"))} ${chip(inp.value.trim(), COLORS[colOptions(tb, col).length % COLORS.length])}</button>` : "")
          + (cur.size && ty === "select" ? `<button type="button" data-clear="1" class="muted">${I("close")} ${esc(t("tbl.clear"))}</button>` : "");
      };
      list.onclick = (e) => {
        const b = e.target.closest("button"); if (!b) return;
        const v = b.dataset.new ? inp.value.trim().replace(/[|,]/g, "") : b.dataset.v;
        if (b.dataset.clear) { closePopup(); return set(""); }
        if (ty === "select") { closePopup(); return set(v); }
        cur.has(v) ? cur.delete(v) : cur.add(v);
        set([...cur]);
        closePopup();
      };
      inp.oninput = draw;
      inp.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); list.querySelector("button")?.click(); } };
      draw();
      popup(td, box);
      inp.focus();
      return;
    }
    if (ty === "rating") return; // stars handle clicks themselves
    const box = document.createElement("form");
    box.className = "blk-ask cell";
    const v = unesc(raw);
    const inputType = ty === "date" ? "date" : ty === "number" ? "text" : ty === "url" ? "url" : "text";
    box.innerHTML = `<input type="${inputType}" value="${esc(ty === "person" ? v.replace(/^\[\[|\]\]$/g, "") : v)}"${ty === "number" ? ' inputmode="decimal"' : ""}>`;
    const inp = box.querySelector("input");
    box.onsubmit = (e) => { e.preventDefault(); closePopup(); set(inp.value); };
    inp.onkeydown = (e) => { if (e.key === "Tab") { e.preventDefault(); closePopup(); set(inp.value); } };
    if (ty === "date") inp.onchange = () => { closePopup(); set(inp.value); };
    popup(td, box);
    box.style.minWidth = Math.max(td.offsetWidth, 160) + "px";
    inp.focus();
    if (ty === "date") try { inp.showPicker?.(); } catch {}
  }

  function cellHtml(col, raw) {
    const ty = colType(tb, col), v = typed(tb, col, raw);
    switch (ty) {
      case "checkbox": return `<input type="checkbox" ${v ? "checked" : ""} ${editable ? "" : "disabled"} tabindex="-1">`;
      case "select": { if (!v) return ""; const o = colOptions(tb, col).find((x) => x.name === v); return chip(v, o?.color); }
      case "multi": return v.map((x) => chip(x, colOptions(tb, col).find((o) => o.name === x)?.color)).join(" ");
      case "rating": { const max = ratingMax(tb, col); let s = ""; for (let k = 1; k <= max; k++) s += `<button type="button" class="star${k <= v ? " on" : ""}" data-star="${k}" ${editable ? "" : "disabled"}>★</button>`; return `<span class="stars">${s}</span>`; }
      case "date": return v ? `<span class="date-chip">${I("calendar_month")}${fmtDate(v)}</span>` : "";
      case "number": return v === null ? "" : esc(typeof v === "number" ? v.toLocaleString(LANG) : v);
      case "url": return v ? `<a href="${esc(/^https?:\/\//.test(v) ? v : "https://" + v)}" target="_blank" rel="noopener">${esc(v.replace(/^https?:\/\/(www\.)?/, "").slice(0, 40))}</a>` : "";
      case "person": return v ? String(v).split(",").map((p) => { const n = p.trim().replace(/^@?\[\[|\]\]$/g, ""); return `<a class="mention" href="#/find/${encodeURIComponent(n)}">@${esc(n)}</a>`; }).join(" ") : "";
      default: return v ? inlineText(raw, { link: true }) : "";
    }
  }

  function draw() {
    let idx = tb.rows.map((_, i) => i);
    if (filter) idx = idx.filter((i) => tb.rows[i].some((c) => unesc(c).toLocaleLowerCase(LANG).includes(filter)));
    if (sort) { const tmp = cloneTable(tb); tmp.rows = tmp.rows.map((r, i) => [...r, String(i)]); tmp.header = [...tmp.header, "__i"]; sortRows(tmp, sort[0], sort[1]); const order = tmp.rows.map((r) => +r[r.length - 1]); idx = order.filter((i) => idx.includes(i)); }
    head.querySelector(".smart-count").textContent = filter ? `${idx.length}/${tb.rows.length}` : String(tb.rows.length);
    let h = "<thead><tr>";
    for (const col of tb.header) {
      const ty = colType(tb, col);
      h += `<th data-col="${esc(col)}" class="t-${esc(ty)}"><button type="button" class="th-btn">${I(TYPE_ICONS[ty])}<span>${esc(col)}</span></button></th>`;
    }
    if (editable) h += `<th class="th-add"><button type="button" class="th-btn add-col" title="${esc(t("tbl.addCol"))}">${I("add")}</button></th>`;
    h += "</tr></thead><tbody>";
    for (const ri of idx) {
      h += `<tr data-row="${ri}">`;
      tb.header.forEach((col, ci) => { h += `<td data-col="${esc(col)}" class="t-${esc(colType(tb, col))}">${cellHtml(col, tb.rows[ri][ci] ?? "")}</td>`; });
      if (editable) h += `<td class="row-tools"><button type="button" class="row-menu" title="${esc(t("action.more"))}">${I("more_vert")}</button></td>`;
      h += "</tr>";
    }
    if (!idx.length) h += `<tr class="empty"><td colspan="${tb.header.length + (editable ? 1 : 0)}">${esc(filter ? t("tbl.noMatch") : t("tbl.empty"))}</td></tr>`;
    table.innerHTML = h + "</tbody>";
  }

  table.addEventListener("click", (e) => {
    const th = e.target.closest("th");
    if (th) {
      if (th.classList.contains("th-add")) return addColumn(th);
      return headerMenu(th, th.dataset.col);
    }
    if (e.target.closest("a")) return;
    const td = e.target.closest("td");
    if (!td || !editable) return;
    const ri = +td.parentElement.dataset.row;
    if (td.classList.contains("row-tools")) {
      return popup(td, menuEl([
        { icon: "arrow_upward", label: t("tbl.rowAbove"), run: () => commit((c) => c.rows.splice(ri, 0, c.header.map((h) => (colType(c, h) === "checkbox" ? "[ ]" : "")))) },
        { icon: "arrow_downward", label: t("tbl.rowBelow"), run: () => commit((c) => c.rows.splice(ri + 1, 0, c.header.map((h) => (colType(c, h) === "checkbox" ? "[ ]" : "")))) },
        { icon: "content_copy", label: t("tbl.duplicate"), run: () => commit((c) => c.rows.splice(ri + 1, 0, [...c.rows[ri]])) },
        "-",
        { icon: "delete", label: t("tbl.deleteRow"), danger: true, run: () => commit((c) => c.rows.splice(ri, 1)) },
      ]));
    }
    const star = e.target.closest("[data-star]");
    if (star) {
      const col = td.dataset.col, i = tb.header.indexOf(col), n = +star.dataset.star;
      return commit((c) => { c.rows[ri][i] = cellText(c, col, typed(c, col, c.rows[ri][i]) === n ? 0 : n); });
    }
    if (isNaN(ri)) return;
    editCell(td, ri, td.dataset.col);
  });
  if (editable) table.addEventListener("keydown", (e) => { if (e.key === " " && e.target.matches("input[type=checkbox]")) e.preventDefault(); });
  draw();
  return root;
}

// ------------------------------------------------------------------ charts

/** Parses a ```chart block: `key: value` lines, optional `---` + CSV data. */
export function parseChartSpec(text) {
  const spec = { type: "bar" };
  const [head, ...rest] = text.split(/^---\s*$/m);
  for (const line of head.split("\n")) {
    const m = /^\s*([a-zA-Z_]+)\s*:\s*(.*?)\s*(?:\s#.*)?$/.exec(line);
    if (m) spec[m[1].toLowerCase()] = m[2].replace(/^["']|["']$/g, "");
  }
  if (rest.length) {
    const rows = rest.join("---").split("\n").map((l) => l.trim()).filter(Boolean).map((l) => l.split(/\s*[,;\t]\s*/));
    if (rows.length) spec.csv = { header: rows[0], rows: rows.slice(1) };
  }
  return spec;
}

/** A table JSON (from the server or tableJson()) for the chart. */
export function tableJson(tb) {
  return { id: tb.schema?.id ?? null, columns: tb.header.map((h) => ({ name: h, type: colType(tb, h) })), rows: tb.rows.map((r) => Object.fromEntries(tb.header.map((h, i) => [h, typed(tb, h, r[i])]))) };
}

const num = (v) => { const n = typeof v === "number" ? v : Array.isArray(v) ? v.length : v === true ? 1 : parseFloat(String(v ?? "").replace(",", ".")); return Number.isFinite(n) ? n : 0; };

function niceTicks(max, n = 5) {
  if (!(max > 1e-9) || !Number.isFinite(max)) return [0, 1];
  const raw = max / n, mag = 10 ** Math.floor(Math.log10(raw)), step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) || raw;
  const ticks = [];
  for (let i = 0; i <= 2 * n && i * step <= max + step * 0.001; i++) ticks.push(+(i * step).toFixed(10));
  if (ticks[ticks.length - 1] < max) ticks.push(+(ticks[ticks.length - 1] + step).toFixed(10));
  return ticks;
}

/** Draws a chart as SVG. `data` = table JSON ({columns, rows}) or null for CSV specs. */
export function renderChart(spec, data) {
  const el = document.createElement("figure");
  el.className = "mc-chart";
  let rows, x = spec.x, ys;
  if (spec.csv) {
    const H = spec.csv.header;
    rows = spec.csv.rows.map((r) => Object.fromEntries(H.map((h, i) => [h, r[i] ?? ""])));
    x ||= H[0];
    ys = (spec.y ? spec.y.split(",").map((s) => s.trim()) : H.filter((h) => h !== x));
  } else if (data) {
    rows = data.rows;
    x ||= data.columns[0]?.name;
    ys = spec.y ? spec.y.split(",").map((s) => s.trim()) : data.columns.filter((c) => c.name !== x && ["number", "rating", "checkbox"].includes(c.type)).map((c) => c.name);
    if (!ys.length) ys = ["count"];
  } else {
    el.innerHTML = `<div class="chart-error">${esc(t("chart.noData"))}</div>`;
    return el;
  }
  // Group by x (sums), keeping first-seen order; "count" counts rows.
  const groups = new Map();
  for (const r of rows) {
    const keys = Array.isArray(r[x]) ? r[x] : [r[x]];
    for (const k0 of keys) {
      const k = k0 === null || k0 === undefined || k0 === "" ? "—" : k0 === true ? "✓" : k0 === false ? "✗" : String(k0);
      const g = groups.get(k) || ys.map(() => 0);
      ys.forEach((y, i) => { g[i] += y === "count" ? 1 : num(r[y]); });
      groups.set(k, g);
    }
  }
  const labels = [...groups.keys()], series = ys.map((y, i) => ({ name: y === "count" ? t("chart.count") : y, values: labels.map((l) => groups.get(l)[i]) }));
  const type = (spec.type || "bar").toLowerCase();
  const W = 720, title = spec.title ? `<figcaption>${esc(spec.title)}</figcaption>` : "";
  const fmt = (v) => (Math.abs(v) >= 1000 ? v.toLocaleString(LANG, { maximumFractionDigits: 0 }) : v.toLocaleString(LANG, { maximumFractionDigits: 2 }));
  if (!labels.length) { el.innerHTML = `${title}<div class="chart-error">${esc(t("chart.noData"))}</div>`; return el; }
  let svg;
  if (type === "pie" || type === "donut") {
    const vals = series[0].values.map((v) => Math.max(0, v)), total = vals.reduce((a, b) => a + b, 0) || 1;
    const R = 120, r0 = type === "donut" ? 70 : 0, cx = 160, cy = 150, H = 300;
    let a = -Math.PI / 2, paths = "";
    vals.forEach((v, i) => {
      const da = (v / total) * Math.PI * 2;
      if (da <= 0) return;
      const a2 = a + Math.min(da, Math.PI * 2 - 1e-4), large = da > Math.PI ? 1 : 0;
      const p = (rr, an) => `${(cx + rr * Math.cos(an)).toFixed(2)} ${(cy + rr * Math.sin(an)).toFixed(2)}`;
      const d = r0 ? `M${p(R, a)}A${R} ${R} 0 ${large} 1 ${p(R, a2)}L${p(r0, a2)}A${r0} ${r0} 0 ${large} 0 ${p(r0, a)}Z` : `M${cx} ${cy}L${p(R, a)}A${R} ${R} 0 ${large} 1 ${p(R, a2)}Z`;
      paths += `<path d="${d}" class="s${i % 8}"><title>${esc(labels[i])}: ${fmt(v)}</title></path>`;
      a += da;
    });
    const legend = labels.map((l, i) => `<g transform="translate(330 ${40 + i * 26})"><rect width="14" height="14" rx="3" class="s${i % 8}"/><text x="22" y="12">${esc(l)} · ${fmt(vals[i])} (${Math.round((vals[i] / total) * 100)}%)</text></g>`).join("");
    svg = `<svg viewBox="0 0 ${W} ${Math.max(H, 60 + labels.length * 26)}" role="img">${paths}${r0 ? `<text x="${cx}" y="${cy + 6}" text-anchor="middle" class="big">${fmt(total)}</text>` : ""}${legend}</svg>`;
  } else {
    const H = 300, L = 52, R = 16, T = series.length > 1 ? 34 : 14, B = 46, pw = W - L - R, ph = H - T - B;
    const all = series.flatMap((s) => s.values), max = Math.max(0, ...all), min = Math.min(0, ...all);
    const ticks = niceTicks(max - min);
    const top = min + ticks[ticks.length - 1];
    const yOf = (v) => T + ph - ((v - min) / (top - min || 1)) * ph;
    let g = ticks.map((tk) => `<line x1="${L}" x2="${W - R}" y1="${yOf(min + tk)}" y2="${yOf(min + tk)}" class="grid"/><text x="${L - 8}" y="${yOf(min + tk) + 4}" text-anchor="end" class="axis">${fmt(min + tk)}</text>`).join("");
    const band = pw / labels.length;
    const every = Math.ceil(labels.length / Math.floor(pw / 64));
    labels.forEach((l, i) => { if (i % every === 0) g += `<text x="${L + band * (i + 0.5)}" y="${H - B + 18}" text-anchor="middle" class="axis">${esc(l.length > 14 ? l.slice(0, 13) + "…" : l)}</text>`; });
    if (type === "line" || type === "area") {
      series.forEach((s, si) => {
        const pts = s.values.map((v, i) => [L + band * (i + 0.5), yOf(v)]);
        const d = pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join("");
        if (type === "area") g += `<path d="${d}L${pts[pts.length - 1][0]} ${yOf(Math.max(min, 0))}L${pts[0][0]} ${yOf(Math.max(min, 0))}Z" class="s${si % 8} area"/>`;
        g += `<path d="${d}" class="s${si % 8} line"/>`;
        if (pts.length <= 40) g += pts.map((p, i) => `<circle cx="${p[0]}" cy="${p[1]}" r="3.5" class="s${si % 8} dot"><title>${esc(labels[i])} · ${esc(s.name)}: ${fmt(s.values[i])}</title></circle>`).join("");
      });
    } else {
      const inner = band * 0.72, bw = inner / series.length;
      series.forEach((s, si) => s.values.forEach((v, i) => {
        const x0 = L + band * i + (band - inner) / 2 + bw * si, y0 = yOf(Math.max(v, 0)), y1 = yOf(Math.min(v, 0));
        g += `<rect x="${x0.toFixed(1)}" y="${y0.toFixed(1)}" width="${Math.max(1, bw - 2).toFixed(1)}" height="${Math.max(0, y1 - y0).toFixed(1)}" rx="3" class="s${si % 8}"><title>${esc(labels[i])} · ${esc(s.name)}: ${fmt(v)}</title></rect>`;
        if (labels.length * series.length <= 16) g += `<text x="${(x0 + bw / 2 - 1).toFixed(1)}" y="${(y0 - 5).toFixed(1)}" text-anchor="middle" class="val">${fmt(v)}</text>`;
      }));
    }
    const legend = series.length > 1 ? series.map((s, i) => `<g transform="translate(${L + i * 140} 6)"><rect width="12" height="12" rx="3" class="s${i % 8}"/><text x="18" y="11" class="axis">${esc(s.name)}</text></g>`).join("") : "";
    svg = `<svg viewBox="0 0 ${W} ${H}" role="img">${legend}${g}<line x1="${L}" x2="${W - R}" y1="${yOf(0)}" y2="${yOf(0)}" class="zero"/></svg>`;
  }
  el.innerHTML = title + svg;
  return el;
}

// ------------------------------------------------------------------ sandboxed HTML, embeds

const frames = new Map(); // window -> iframe, for height messages
addEventListener("message", (e) => {
  const f = frames.get(e.source);
  if (!f || !e.data || typeof e.data !== "object") return;
  if (e.data.type === "mc-height" && !f.dataset.fixed) f.style.height = Math.min(Math.max(+e.data.h || 0, 60), 2400) + "px";
});
function track(iframe) {
  const watch = () => {
    for (const [w, f] of frames) if (!f.isConnected) frames.delete(w); // redrawn since
    if (iframe.contentWindow) frames.set(iframe.contentWindow, iframe);
  };
  iframe.addEventListener("load", watch);
  return iframe;
}

/** Live preview of HTML source (a ```html block or a design), sandboxed. */
export function htmlFrame(html, height) {
  const wrap = document.createElement("div");
  wrap.className = "mc-frame";
  const f = document.createElement("iframe");
  f.setAttribute("sandbox", "allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms allow-modals");
  f.setAttribute("referrerpolicy", "no-referrer");
  f.loading = "lazy";
  if (height) { f.style.height = height + "px"; f.dataset.fixed = "1"; }
  track(f);
  // Handed over as the frame's name: a sandboxed page has no origin to address a message to,
  // and only the host page this frame starts with gets to read (and clear) it.
  f.name = encodeURIComponent(html);
  f.src = "/frame.html";
  wrap.append(f);
  return wrap;
}

/** The path as the browser will request it: `..` (also as %2e%2e) must not lead elsewhere. */
function isArtifactUrl(src) {
  let u;
  try { u = new URL(src, location.origin); } catch { return false; }
  return u.origin === location.origin && u.pathname === src.split(/[?#]/)[0] && /^\/(api\/artifact|s\/[0-9a-f]{36}\/file)\//.test(u.pathname);
}

/** An .html file of the vault (served sandboxed by /api/artifact/…). */
export function artifactFrame(src, name, height) {
  const wrap = document.createElement("div");
  wrap.className = "mc-frame artifact";
  if (!isArtifactUrl(src)) return wrap;
  const bar = document.createElement("div");
  bar.className = "frame-bar";
  bar.innerHTML = `${I("web")}<span>${esc(name || src.split("/").pop())}</span><a href="${esc(src)}" target="_blank" rel="noopener" title="${esc(t("embed.open"))}">${I("open_in_new")}</a>`;
  const f = document.createElement("iframe");
  f.setAttribute("sandbox", "allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms allow-modals");
  f.loading = "lazy";
  f.src = src;
  f.style.height = (height || 520) + "px";
  f.dataset.fixed = "1";
  wrap.append(bar, f);
  return wrap;
}

export function urlEmbed(url) {
  const wrap = document.createElement("div");
  wrap.className = "mc-frame url";
  let src = null, video = false;
  try {
    const u = new URL(url);
    // Never this server itself: with scripts and its own origin it would be the app.
    if (u.protocol !== "https:" || u.origin === location.origin) throw 0;
    const yt = /(?:youtube\.com\/(?:watch\?.*v=|shorts\/)|youtu\.be\/)([\w-]{6,})/.exec(url);
    const vm = /vimeo\.com\/(\d+)/.exec(url);
    if (yt) { src = `https://www.youtube-nocookie.com/embed/${yt[1]}`; video = true; }
    else if (vm) { src = `https://player.vimeo.com/video/${vm[1]}`; video = true; }
    else src = u.href;
  } catch { wrap.textContent = url; return wrap; }
  const f = document.createElement("iframe");
  f.src = src;
  f.loading = "lazy";
  f.setAttribute("referrerpolicy", "strict-origin-when-cross-origin");
  f.setAttribute("allowfullscreen", "");
  if (!video) f.setAttribute("sandbox", "allow-scripts allow-same-origin allow-popups allow-forms");
  else f.setAttribute("allow", "encrypted-media; picture-in-picture; fullscreen");
  if (video) wrap.classList.add("video");
  wrap.append(f);
  if (!video) {
    const bar = document.createElement("div");
    bar.className = "frame-bar";
    bar.innerHTML = `${I("public")}<span>${esc(src.replace(/^https:\/\//, ""))}</span><a href="${esc(src)}" target="_blank" rel="noopener">${I("open_in_new")}</a>`;
    wrap.prepend(bar);
  }
  return wrap;
}

// ------------------------------------------------------------------ callouts, chips

const CALLOUT_ICONS = { note: "edit_note", info: "info", tip: "lightbulb", hint: "lightbulb", important: "priority_high", success: "check_circle", check: "check_circle", done: "check_circle", question: "help", help: "help", faq: "help", warning: "warning", caution: "warning", attention: "warning", danger: "error", error: "error", bug: "bug_report", example: "list", quote: "format_quote", cite: "format_quote", abstract: "summarize", summary: "summarize", tldr: "summarize", todo: "checklist", failure: "cancel", fail: "cancel" };
export const calloutKind = (k) => (CALLOUT_ICONS[k] ? k : "note");
export const calloutIcon = (k) => CALLOUT_ICONS[k] || "edit_note";

/** Turns `> [!type]± Title` blockquotes into (foldable) callouts. */
export function enhanceCallouts(root) {
  for (const bq of root.querySelectorAll("blockquote:not(.callout)")) {
    const p = bq.firstElementChild;
    if (!p || p.tagName !== "P") continue;
    const first = p.firstChild;
    if (!first || first.nodeType !== 3) continue;
    const m = /^\s*\[!([\w-]+)\]([+-]?)[ \t]*([^\n]*)/.exec(first.data);
    if (!m) continue;
    const kind = m[1].toLowerCase(), fold = m[2];
    first.data = first.data.slice(m[0].length).replace(/^\n/, "");
    const br = p.firstChild?.nextSibling;
    if (!first.data && br?.nodeType === 1 && br.tagName === "BR") br.remove();
    const box = document.createElement(fold ? "details" : "div");
    box.className = `callout callout-${calloutKind(kind)}`;
    if (fold === "+") box.open = true;
    const head = document.createElement(fold ? "summary" : "div");
    head.className = "callout-title";
    head.innerHTML = I(calloutIcon(kind));
    const tt = document.createElement("span");
    tt.textContent = m[3].trim() || t("callout." + calloutKind(kind)) || kind;
    head.append(tt);
    const body = document.createElement("div");
    body.className = "callout-body";
    if (!p.textContent.trim() && !p.querySelector("img")) p.remove();
    while (bq.firstChild) body.append(bq.firstChild);
    box.append(head, body);
    bq.replaceWith(box);
  }
}

const DATE_RE = /(^|[\s(])@(\d{4}-\d{2}-\d{2})\b/g;
/** `@2026-12-15` → date chip, `@[[Name]]` → mention chip. Skips code. */
export function enhanceChips(root, { dateHref } = {}) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: (n) => (n.parentElement.closest("code, pre, a, .smart-tbl, textarea, .cm-editor") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
  const hits = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) if (n.data.includes("@")) hits.push(n);
  for (const n of hits) {
    // Mention: text ending in "@" right before a wikilink.
    const next = n.nextSibling;
    if (n.data.endsWith("@") && next?.nodeType === 1 && next.matches("a.wikilink")) {
      n.data = n.data.slice(0, -1);
      next.classList.add("mention");
      if (!next.textContent.startsWith("@")) next.textContent = "@" + next.textContent;
    }
    if (!DATE_RE.test(n.data)) continue;
    DATE_RE.lastIndex = 0;
    const frag = document.createDocumentFragment();
    let last = 0;
    for (const m of n.data.matchAll(DATE_RE)) {
      const at = m.index + m[1].length;
      frag.append(n.data.slice(last, at));
      const a = document.createElement("a");
      a.className = "date-chip";
      a.href = dateHref ? dateHref(m[2]) : "#";
      a.innerHTML = I("calendar_month") + fmtDate(m[2]);
      a.title = m[2];
      frag.append(a);
      last = at + 1 + m[2].length;
    }
    frag.append(n.data.slice(last));
    n.replaceWith(frag);
  }
}

/** `==text==` → <mark> (Obsidian highlight). Skips code. */
export function enhanceHighlights(root) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, { acceptNode: (n) => (n.parentElement.closest("code, pre, textarea, .cm-editor") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT) });
  const hits = [];
  for (let n = walker.nextNode(); n; n = walker.nextNode()) if (/==[^=\n]+==/.test(n.data)) hits.push(n);
  for (const n of hits) {
    const frag = document.createDocumentFragment();
    let last = 0;
    for (const m of n.data.matchAll(/==([^=\n]+)==/g)) {
      frag.append(n.data.slice(last, m.index));
      const mk = document.createElement("mark");
      mk.textContent = m[1];
      frag.append(mk);
      last = m.index + m[0].length;
    }
    frag.append(n.data.slice(last));
    n.replaceWith(frag);
  }
}

/** Hydrates server-rendered blocks inside `root`. */
export function hydrate(root, ctx = {}) {
  enhanceCallouts(root);
  enhanceChips(root, ctx);
  enhanceHighlights(root);
  for (const el of root.querySelectorAll(".smart-table[data-spec]")) {
    const tableEl = el.nextElementSibling?.tagName === "TABLE" ? el.nextElementSibling : null;
    let w;
    const line = el.dataset.line !== undefined ? +el.dataset.line : null;
    const src = line !== null && ctx.tableAt ? ctx.tableAt(line) : null;
    if (src) w = renderSmartTable(src, { onChange: ctx.onTableChange ? (tb) => ctx.onTableChange(src, tb) : null, readonly: !ctx.onTableChange });
    else {
      try {
        const j = JSON.parse(el.dataset.spec);
        const tb = { schema: { id: j.id, columns: Object.fromEntries(j.columns.filter((c) => c.type !== "text").map((c) => [c.name, { type: c.type, options: c.options, max: c.max }])) }, header: j.columns.map((c) => c.name), align: [], rows: j.rows.map((r) => j.columns.map((c) => { const v = r[c.name]; return c.type === "checkbox" ? (v ? "[x]" : "[ ]") : Array.isArray(v) ? v.join(", ") : v === null ? "" : String(v); })) };
        w = renderSmartTable(tb, { readonly: true });
      } catch { continue; }
    }
    if (tableEl) tableEl.replaceWith(w); else el.after(w);
    el.remove();
  }
  for (const el of root.querySelectorAll(".chart-view[data-spec]")) {
    const spec = parseChartSpec(el.dataset.spec);
    let data = null;
    try { data = el.dataset.table ? JSON.parse(el.dataset.table) : null; } catch {}
    if (ctx.chartData && !spec.csv) data = ctx.chartData(spec) || data;
    el.replaceWith(renderChart(spec, data));
  }
  for (const el of root.querySelectorAll(".html-view[data-html]")) el.replaceWith(htmlFrame(el.dataset.html));
  for (const el of root.querySelectorAll(".artifact-embed[data-src]")) el.replaceWith(artifactFrame(ctx.mapSrc ? ctx.mapSrc(el.dataset.src) : el.dataset.src, el.dataset.name, +el.dataset.height || 0));
  for (const el of root.querySelectorAll(".url-embed[data-url]")) el.replaceWith(urlEmbed(el.dataset.url));
}
