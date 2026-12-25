// The note editor: CodeMirror 6 with an Obsidian/Docs-like live preview.
// Markdown stays the source of truth; formatting marks are hidden away from the
// cursor and blocks (smart tables, charts, designs, embeds) render in place.
//
// `createEditor` returns an adapter with the parts of the <textarea> API that
// app.js uses (value, selectionStart/End, setRangeText, events…).

import * as CM from "/vendor/cm.js";
import { t, LANG } from "/i18n.js";
import {
  findTables, renderSmartTable, tableToMarkdown, parseChartSpec, renderChart, tableJson,
  htmlFrame, artifactFrame, urlEmbed, calloutIcon, calloutKind, newTableMarkdown,
} from "/blocks.js";

// Hand-written links may hold a bare "%"; take those as they are.
const safeDecode = (s) => { try { return decodeURIComponent(s); } catch { return s; } };

const { EditorState, EditorView, Decoration, WidgetType, StateField, StateEffect, Annotation, Prec, Compartment, keymap } = CM;
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const IMAGE_EXT = /\.(png|jpe?g|gif|webp|svg|avif|bmp)$/i;

/** Marks transactions made by code (loading a note…): they are not user edits. */
const programmatic = Annotation.define();
const setFocus = StateEffect.define();
const setNotes = StateEffect.define(); // {comments, suggestions}
const refresh = StateEffect.define();

let hooks = {};
let iconFn = (n) => "";
const I = (n) => `<i class="ico">${iconFn(n)}</i>`;

// ------------------------------------------------------------------ widgets

class Bullet extends WidgetType {
  constructor(level) { super(); this.level = level; }
  eq(o) { return o.level === this.level; }
  toDOM() { const s = document.createElement("span"); s.className = "cm-bullet"; s.textContent = ["•", "◦", "▪"][this.level % 3]; return s; }
}

class Check extends WidgetType {
  constructor(on, pos) { super(); this.on = on; this.pos = pos; }
  eq(o) { return o.on === this.on && o.pos === this.pos; }
  toDOM(view) {
    const c = document.createElement("input");
    c.type = "checkbox";
    c.className = "cm-task";
    c.checked = this.on;
    c.addEventListener("mousedown", (e) => e.preventDefault());
    c.addEventListener("click", (e) => {
      e.preventDefault();
      const ch = view.state.doc.sliceString(this.pos + 1, this.pos + 2);
      view.dispatch({ changes: { from: this.pos + 1, to: this.pos + 2, insert: ch === " " ? "x" : " " }, userEvent: "input.task" });
    });
    return c;
  }
  ignoreEvent() { return true; }
}

class Hr extends WidgetType {
  eq() { return true; }
  toDOM() { const s = document.createElement("span"); s.className = "cm-hr"; return s; }
}

class Icon extends WidgetType {
  constructor(name, cls) { super(); this.name = name; this.cls = cls; }
  eq(o) { return o.name === this.name; }
  toDOM() { const s = document.createElement("span"); s.className = this.cls; s.innerHTML = I(this.name); return s; }
}

class Img extends WidgetType {
  constructor(src, alt, width) { super(); this.src = src; this.alt = alt; this.width = width; }
  eq(o) { return o.src === this.src && o.width === this.width; }
  toDOM() {
    const i = document.createElement("img");
    i.className = "cm-img";
    i.src = this.src;
    i.alt = this.alt || "";
    i.loading = "lazy";
    if (this.width) i.style.width = this.width + "px";
    return i;
  }
}

/** A rendered block that replaces its source while the cursor is elsewhere. */
class Block extends WidgetType {
  constructor(kind, text, from, render) { super(); this.kind = kind; this.text = text; this.from = from; this.render = render; }
  eq(o) { return o.kind === this.kind && o.text === this.text && o.from === this.from; }
  toDOM(view) {
    const wrap = document.createElement("div");
    wrap.className = "cm-block cm-block-" + this.kind;
    const edit = document.createElement("button");
    edit.type = "button";
    edit.className = "cm-block-edit";
    edit.title = t("editor.editSource");
    edit.innerHTML = I("code");
    edit.addEventListener("mousedown", (e) => e.preventDefault());
    edit.addEventListener("click", () => {
      const pos = Math.min(this.from + 1, view.state.doc.length);
      view.dispatch({ selection: { anchor: this.posInside(view) ?? pos }, scrollIntoView: true });
      view.focus();
    });
    try { wrap.append(this.render(view, this)); } catch (e) { wrap.textContent = String(e); }
    wrap.append(edit);
    return wrap;
  }
  /** Where to put the cursor to edit the source (first content line). */
  posInside(view) {
    const line = view.state.doc.lineAt(this.from);
    return line.number < view.state.doc.lines ? view.state.doc.line(line.number + 1).from : line.to;
  }
  ignoreEvent() { return true; }
  get estimatedHeight() { return this.kind === "table" ? 160 : 240; }
}

class Sugg extends WidgetType {
  constructor(s) { super(); this.s = s; }
  eq(o) { return o.s.id === this.s.id && o.s.new === this.s.new; }
  toDOM() {
    const w = document.createElement("span");
    w.className = "cm-sugg";
    w.innerHTML = `<ins>${esc(this.s.new)}</ins><span class="cm-sugg-tools"><button type="button" data-a="1" title="${esc(t("sugg.accept"))}">${I("check")}</button><button type="button" data-a="0" title="${esc(t("sugg.reject"))}">${I("close")}</button></span>`;
    w.title = `${this.s.author}${this.s.reason ? " — " + this.s.reason : ""}`;
    w.addEventListener("mousedown", (e) => e.preventDefault());
    w.addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) hooks.onSuggestion?.(this.s.id, b.dataset.a === "1"); });
    return w;
  }
  ignoreEvent() { return true; }
}

class Front extends WidgetType {
  ignoreEvent() { return true; }
  constructor(keys) { super(); this.keys = keys; }
  eq(o) { return o.keys === this.keys; }
  toDOM() {
    const d = document.createElement("div");
    d.className = "cm-front";
    d.addEventListener("mousedown", (e) => { e.preventDefault(); hooks.openProps?.(); });
    d.innerHTML = `${I("sell")}<span>${esc(t("props.title"))}</span><span class="muted">${esc(this.keys)}</span>`;
    return d;
  }
}

// ------------------------------------------------------------------ block renderers

function tableRender(view, w) {
  const tb = findTables(w.text)[0];
  if (!tb) { const p = document.createElement("pre"); p.textContent = w.text; return p; }
  return renderSmartTable(tb, {
    readonly: view.state.readOnly,
    onChange: (next) => {
      // Locate the table again: the document may have changed since this widget was drawn.
      const doc = view.state.doc;
      const startLine = doc.lineAt(Math.min(w.from, doc.length)).number - 1;
      const all = findTables(doc.toString());
      const cur = all.find((x) => x.start === startLine) || all.find((x) => doc.toString().split("\n").slice(x.start, x.end).join("\n") === w.text);
      if (!cur) return;
      const from = doc.line(cur.start + 1).from, to = doc.line(cur.end).to;
      view.dispatch({ changes: { from, to, insert: tableToMarkdown(next) }, userEvent: "input.table" });
    },
  });
}

function fenceRender(lang, code) {
  return (view) => {
    if (lang === "chart") {
      const spec = parseChartSpec(code);
      const holder = document.createElement("div");
      const draw = (data) => { holder.replaceChildren(renderChart(spec, data)); };
      if (spec.csv) draw(null);
      else {
        const local = chartTable(view.state.doc.toString(), spec.table);
        if (local !== undefined) draw(local);
        else if (hooks.chartData) Promise.resolve(hooks.chartData(spec)).then(draw, () => draw(null));
        else draw(null);
      }
      return holder;
    }
    if (lang === "html") return htmlFrame(code);
    if (lang === "embed") return urlEmbed(code.trim().split("\n")[0].trim());
    const el = document.createElement("div");
    if (lang === "mermaid") hooks.renderMermaid?.(el, code);
    else if (lang === "base") hooks.renderBase?.(el, code);
    return el;
  };
}

/** Table JSON for `table: x` from this note; undefined when it lives elsewhere. */
export function chartTable(doc, which) {
  if (which && /^\[\[/.test(which.trim())) return undefined;
  const all = findTables(doc);
  const w = (which || "").trim();
  const tb = w ? all.find((x) => x.id === w) || all[+w] : all[0];
  return tb ? tableJson(tb) : null;
}

// ------------------------------------------------------------------ live preview

const HIDE = Decoration.replace({});
const lineDeco = (cls) => Decoration.line({ class: cls });
const mark = (cls, attrs) => Decoration.mark({ class: cls, attributes: attrs });

function frontmatterRange(doc) {
  if (doc.lines < 2 || !/^﻿?---\s*$/.test(doc.line(1).text)) return null;
  for (let i = 2; i <= Math.min(doc.lines, 400); i++) if (/^(---|\.\.\.)\s*$/.test(doc.line(i).text)) return { from: 0, to: doc.line(i).to, endLine: i };
  return null;
}

function findQuote(text, c) {
  if (!c.quote) return -1;
  let best = -1, bestScore = -1, i = text.indexOf(c.quote);
  while (i >= 0) {
    let sc = 0;
    if (c.prefix && text.slice(Math.max(0, i - c.prefix.length), i) === c.prefix) sc += 2;
    if (c.suffix && text.slice(i + c.quote.length, i + c.quote.length + c.suffix.length) === c.suffix) sc += 2;
    if (sc > bestScore) { best = i; bestScore = sc; }
    i = text.indexOf(c.quote, i + 1);
  }
  return best;
}

function buildDecorations(state, live) {
  const doc = state.doc, text = doc.toString();
  const { focused, notes } = state.field(meta);
  const out = [];
  const add = (from, to, d) => out.push(d.range(from, to));
  const replaced = []; // block ranges: nothing else may decorate inside them
  const inReplaced = (a, b) => replaced.some(([f, t]) => a < t && b > f);
  const activeLines = new Set();
  if (focused) for (const r of state.selection.ranges) {
    const a = doc.lineAt(r.from).number, b = doc.lineAt(r.to).number;
    for (let n = a; n <= b; n++) activeLines.add(n);
  }
  const active = (from, to) => {
    if (!focused) return false;
    const a = doc.lineAt(from).number, b = doc.lineAt(Math.min(to, doc.length)).number;
    for (let n = a; n <= b; n++) if (activeLines.has(n)) return true;
    return false;
  };

  if (live) {
    // Frontmatter → a compact properties line.
    const fm = frontmatterRange(doc);
    if (fm) {
      if (!active(fm.from, fm.to)) {
        const keys = [];
        for (let i = 2; i < fm.endLine; i++) { const m = /^([\w-]+)\s*:/.exec(doc.line(i).text); if (m) keys.push(m[1]); }
        add(fm.from, fm.to, Decoration.replace({ widget: new Front(keys.join(", ")), block: true }));
      } else for (let i = 1; i <= fm.endLine; i++) add(doc.line(i).from, doc.line(i).from, lineDeco("cm-fm-line"));
      replaced.push([fm.from, fm.to]);
    }
    // Smart tables (and plain ones): interactive while the cursor is elsewhere.
    for (const tb of findTables(text)) {
      const from = doc.line(tb.start + 1).from, to = doc.line(tb.end).to;
      if (inReplaced(from, to)) continue;
      if (active(from, to)) {
        for (let n = tb.start + 1; n <= tb.end; n++) add(doc.line(n).from, doc.line(n).from, lineDeco("cm-table-src"));
        continue;
      }
      add(from, to, Decoration.replace({ widget: new Block("table", doc.sliceString(from, to), from, tableRender), block: true }));
      replaced.push([from, to]);
    }
  }

  const tree = CM.ensureSyntaxTree(state, doc.length, 250) || CM.syntaxTree(state);
  const codeRanges = [];
  tree.iterate({
    enter: (node) => {
      const { name, from, to } = node;
      if (inReplaced(from, to) && name !== "Document") return false;
      if (name === "FencedCode") {
        codeRanges.push([from, to]);
        const first = doc.lineAt(from), last = doc.lineAt(to);
        const info = node.node.getChild("CodeInfo");
        const lang = info ? doc.sliceString(info.from, info.to).trim().toLowerCase() : "";
        if (live && ["chart", "html", "embed", "mermaid", "base"].includes(lang) && !active(from, to) && last.number > first.number) {
          const body = doc.sliceString(first.to + 1, Math.max(first.to + 1, last.from - 1));
          add(first.from, last.to, Decoration.replace({ widget: new Block(lang, body, first.from, fenceRender(lang, body)), block: true }));
          replaced.push([first.from, last.to]);
          return false;
        }
        for (let n = first.number; n <= last.number; n++) {
          const l = doc.line(n);
          add(l.from, l.from, lineDeco("cm-codeblock" + (n === first.number ? " cm-code-first" : "") + (n === last.number ? " cm-code-last" : "")));
        }
        if (live && !active(from, to)) {
          const fl = first.text.match(/^\s*(`{3,}|~{3,})/);
          if (fl) add(first.from, first.from + first.text.indexOf(fl[1]) + fl[1].length, mark("cm-fence-mark"));
        }
        return false;
      }
      if (name === "InlineCode") { codeRanges.push([from, to]); }
      if (!live) {
        if (/^ATXHeading(\d)$/.test(name)) add(doc.lineAt(from).from, doc.lineAt(from).from, lineDeco("cm-h" + name.slice(-1)));
        return;
      }
      const m = /^ATXHeading(\d)$/.exec(name);
      if (m) {
        const line = doc.lineAt(from);
        add(line.from, line.from, lineDeco("cm-h" + m[1]));
        const hm = node.node.getChild("HeaderMark");
        if (hm && !active(from, to)) add(hm.from, Math.min(hm.to + 1, line.to), HIDE);
        return;
      }
      if (/^SetextHeading(\d)$/.test(name)) { add(doc.lineAt(from).from, doc.lineAt(from).from, lineDeco("cm-h" + name.slice(-1))); return; }
      switch (name) {
        case "EmphasisMark": case "StrikethroughMark": case "CodeMark":
          if (!active(from, to)) add(from, to, HIDE);
          break;
        case "Emphasis": add(from, to, mark("cm-em")); break;
        case "StrongEmphasis": add(from, to, mark("cm-strong")); break;
        case "Strikethrough": add(from, to, mark("cm-strike")); break;
        case "InlineCode": add(from, to, mark("cm-inline-code")); break;
        case "Link": {
          const marks = node.node.getChildren("LinkMark");
          const url = node.node.getChild("URL");
          if (marks.length >= 2 && url) {
            const href = doc.sliceString(url.from, url.to);
            add(marks[0].to, marks[1].from, mark("cm-link", { "data-href": href }));
            if (!active(from, to)) { add(marks[0].from, marks[0].to, HIDE); add(marks[1].from, to, HIDE); }
          }
          return false;
        }
        case "Image": {
          const url = node.node.getChild("URL");
          if (url && !active(from, to)) {
            const href = doc.sliceString(url.from, url.to);
            const alt = doc.sliceString(from + 2, doc.sliceString(from, to).indexOf("]") + from);
            if (/^https:\/\/(www\.|m\.)?(youtube\.com\/(watch|shorts)|youtu\.be\/|vimeo\.com\/)/.test(href)) {
              add(from, to, Decoration.replace({ widget: new Block("embed", href, from, () => urlEmbed(href)) }));
            } else {
              const src = /^(https?:|data:)/.test(href) ? href : hooks.fileUrl?.(safeDecode(href));
              if (src) add(from, to, Decoration.replace({ widget: new Img(src, alt) }));
            }
          }
          return false;
        }
        case "Blockquote": {
          const first = doc.lineAt(from), last = doc.lineAt(to);
          const cm = /^\s*>\s*\[!([\w-]+)\]([+-]?)/.exec(first.text);
          const kind = cm ? calloutKind(cm[1].toLowerCase()) : null;
          for (let n = first.number; n <= last.number; n++) {
            const l = doc.line(n);
            add(l.from, l.from, lineDeco(kind ? `cm-callout cm-callout-${kind}${n === first.number ? " cm-callout-head" : ""}${n === last.number ? " cm-callout-last" : ""}` : "cm-quote"));
          }
          if (cm && !active(first.from, first.to)) {
            const s = first.from + cm.index + cm[0].indexOf("[");
            add(s, first.from + cm.index + cm[0].length, Decoration.replace({ widget: new Icon(calloutIcon(cm[1].toLowerCase()), "cm-callout-icon") }));
          }
          break;
        }
        case "QuoteMark":
          if (!active(from, to)) add(from, Math.min(to + (doc.sliceString(to, to + 1) === " " ? 1 : 0), doc.lineAt(from).to), HIDE);
          break;
        case "ListMark": {
          const line = doc.lineAt(from);
          const item = node.node.parent;
          const task = item?.getChild("Task");
          const bullet = /^[-*+]$/.test(doc.sliceString(from, to));
          if (task && !active(from, to)) { add(from, Math.min(to + 1, line.to), HIDE); break; }
          if (bullet && !active(from, to)) {
            let level = 0;
            for (let p = item?.parent; p; p = p.parent) if (p.name === "BulletList" || p.name === "OrderedList") level++;
            add(from, to, Decoration.replace({ widget: new Bullet(Math.max(0, level - 1)) }));
          }
          add(line.from, line.from, lineDeco("cm-list-line"));
          break;
        }
        case "TaskMarker": {
          const on = /\[[xX]\]/.test(doc.sliceString(from, to));
          if (!active(from, to)) add(from, to, Decoration.replace({ widget: new Check(on, from) }));
          if (on) { const line = doc.lineAt(from); add(Math.min(to + 1, line.to), line.to, mark("cm-task-done")); }
          break;
        }
        case "HorizontalRule":
          if (!active(from, to)) add(from, to, Decoration.replace({ widget: new Hr() }));
          break;
      }
    },
  });

  if (live) inlineSyntax(doc, out, active, (a, b) => inReplaced(a, b) || codeRanges.some(([f, t]) => a < t && b > f));
  annotate(state, text, out, (a, b) => inReplaced(a, b));
  return CM.RangeSet.of(out, true);
}

/** Wikilinks, embeds, tags, @dates, @mentions (lezer markdown doesn't parse these). */
function inlineSyntax(doc, out, active, blocked) {
  const add = (from, to, d) => out.push(d.range(from, to));
  const RE = /(!?)\[\[([^\[\]\n]+?)\]\]|(?<![\w/&#])#([\p{L}\p{N}_/-]*[\p{L}_/-][\p{L}\p{N}_/-]*)|(?<![\w@])@(\d{4}-\d{2}-\d{2})\b|==([^=\n]+)==/gu;
  for (let n = 1; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (!line.text.includes("[[") && !line.text.includes("#") && !line.text.includes("@") && !line.text.includes("==")) continue;
    for (const m of line.text.matchAll(RE)) {
      const from = line.from + m.index, to = from + m[0].length;
      if (blocked(from, to)) continue;
      if (m[2] !== undefined) {
        const [target0, alias] = m[2].split("|");
        const target = target0.trim();
        const isActive = active(from, to);
        if (m[1]) {
          if (isActive) { add(from, to, mark("cm-embed-src")); continue; }
          const file = target.replace(/#.*$/, "");
          const size = alias && /^\d{2,4}$/.test(alias.trim()) ? +alias.trim() : 0;
          if (IMAGE_EXT.test(file)) {
            const src = hooks.fileUrl?.(file);
            if (src) add(from, to, Decoration.replace({ widget: new Img(src, file, size) }));
          } else if (/\.html?$/i.test(file)) {
            const src = hooks.artifactUrl?.(file);
            if (src) add(from, to, Decoration.replace({ widget: new Block("artifact", m[0], from, () => artifactFrame(src, file, size || 0)) }));
          } else add(from, to, Decoration.replace({ widget: new Block("note", target, from, () => { const el = document.createElement("div"); hooks.noteEmbed?.(el, target); return el; }) }));
          continue;
        }
        const mention = line.text[m.index - 1] === "@";
        const label = (alias ?? target).trim();
        const s = mention ? from - 1 : from;
        if (!isActive) {
          add(s, from + 2, HIDE);
          const labelFrom = alias !== undefined ? from + 2 + m[2].indexOf("|") + 1 : from + 2;
          if (alias !== undefined) add(from + 2, labelFrom, HIDE);
          add(labelFrom, to - 2, mark(mention ? "cm-wikilink cm-mention" : "cm-wikilink", { "data-target": target }));
          add(to - 2, to, HIDE);
        } else add(s, to, mark("cm-wikilink-src", { "data-target": target }));
        void label;
      } else if (m[3] !== undefined) {
        if (/^\d+$/.test(m[3])) continue;
        add(from, to, mark("cm-tag", { "data-tag": m[3].toLowerCase() }));
      } else if (m[4] !== undefined) {
        add(from, to, mark("cm-date", { "data-date": m[4] }));
      } else if (m[5] !== undefined) {
        if (!active(from, to)) { add(from, from + 2, HIDE); add(to - 2, to, HIDE); }
        add(from + 2, to - 2, mark("cm-highlight"));
      }
    }
  }
}

/** Comment highlights and suggested edits. */
function annotate(state, text, out, blocked) {
  const { notes } = state.field(meta);
  for (const c of notes.comments || []) {
    if (c.parent || c.resolved) continue;
    const i = findQuote(text, c);
    if (i < 0 || blocked(i, i + c.quote.length)) continue;
    out.push(mark("cm-comment", { "data-comment": String(c.id) }).range(i, i + c.quote.length));
  }
  for (const s of notes.suggestions || []) {
    if (s.status !== "pending") continue;
    const i = text.indexOf(s.old);
    if (i < 0 || text.indexOf(s.old, i + 1) >= 0 || blocked(i, i + s.old.length)) continue;
    out.push(mark("cm-sugg-del", { "data-sugg": String(s.id) }).range(i, i + s.old.length));
    out.push(Decoration.widget({ widget: new Sugg(s), side: 1 }).range(i + s.old.length));
  }
}

const meta = StateField.define({
  create: () => ({ focused: false, notes: {} }),
  update(v, tr) {
    for (const e of tr.effects) {
      if (e.is(setFocus)) v = { ...v, focused: e.value };
      if (e.is(setNotes)) v = { ...v, notes: e.value };
    }
    return v;
  },
});

const liveMode = new Compartment();
function decoField(live) {
  return StateField.define({
    create: (s) => buildDecorations(s, live),
    update(deco, tr) {
      const touched = tr.docChanged || tr.effects.some((e) => e.is(setFocus) || e.is(setNotes) || e.is(refresh));
      if (touched) return buildDecorations(tr.state, live);
      if (tr.selection) {
        // Rebuild only when the set of lines holding the cursor changes.
        const lines = (s) => s.selection.ranges.map((r) => `${s.doc.lineAt(r.from).number}-${s.doc.lineAt(r.to).number}`).join();
        if (lines(tr.startState) !== lines(tr.state)) return buildDecorations(tr.state, live);
      }
      return deco;
    },
    provide: (f) => EditorView.decorations.from(f),
  });
}
const LIVE = decoField(true), SOURCE = decoField(false);

// ------------------------------------------------------------------ highlighting, theme

const hl = CM.HighlightStyle.define([
  { tag: CM.tags.heading, class: "cm-heading" },
  { tag: CM.tags.strong, class: "cm-strong" },
  { tag: CM.tags.emphasis, class: "cm-em" },
  { tag: CM.tags.strikethrough, class: "cm-strike" },
  { tag: CM.tags.link, class: "cm-link-text" },
  { tag: CM.tags.url, class: "cm-url" },
  { tag: CM.tags.monospace, class: "cm-mono" },
  { tag: CM.tags.quote, class: "cm-quote-text" },
  { tag: CM.tags.processingInstruction, class: "cm-meta" },
  { tag: CM.tags.contentSeparator, class: "cm-meta" },
  { tag: CM.tags.comment, class: "cm-c-comment" },
  { tag: [CM.tags.keyword, CM.tags.operatorKeyword], class: "cm-c-keyword" },
  { tag: [CM.tags.string, CM.tags.special(CM.tags.string)], class: "cm-c-string" },
  { tag: [CM.tags.number, CM.tags.bool, CM.tags.null, CM.tags.atom], class: "cm-c-number" },
  { tag: [CM.tags.typeName, CM.tags.className, CM.tags.tagName], class: "cm-c-type" },
  { tag: [CM.tags.propertyName, CM.tags.attributeName], class: "cm-c-prop" },
  { tag: CM.tags.function(CM.tags.variableName), class: "cm-c-fn" },
]);

// ------------------------------------------------------------------ commands

function wrapSel(view, before, after = before, placeholder = "") {
  const r = view.state.selection.main;
  const sel = view.state.sliceDoc(r.from, r.to);
  // Toggle off when already wrapped.
  if (sel && view.state.sliceDoc(r.from - before.length, r.from) === before && view.state.sliceDoc(r.to, r.to + after.length) === after) {
    view.dispatch({ changes: [{ from: r.from - before.length, to: r.from }, { from: r.to, to: r.to + after.length }], selection: { anchor: r.from - before.length, head: r.to - before.length }, userEvent: "input.format" });
    return true;
  }
  const text = sel || placeholder;
  view.dispatch({ changes: { from: r.from, to: r.to, insert: before + text + after }, selection: { anchor: r.from + before.length, head: r.from + before.length + text.length }, userEvent: "input.format" });
  view.focus();
  return true;
}

function setLinePrefix(view, prefix) {
  const { state } = view;
  const changes = [];
  const seen = new Set();
  for (const r of state.selection.ranges) {
    for (let n = state.doc.lineAt(r.from).number; n <= state.doc.lineAt(r.to).number; n++) {
      if (seen.has(n)) continue;
      seen.add(n);
      const l = state.doc.line(n);
      const m = /^(\s*)(#{1,6} |[-*+] \[[ xX]\] |[-*+] |\d+[.)] |> ?)?/.exec(l.text);
      const old = m[2] || "";
      const next = old === prefix ? "" : prefix;
      changes.push({ from: l.from + m[1].length, to: l.from + m[1].length + old.length, insert: next });
    }
  }
  view.dispatch({ changes, userEvent: "input.format" });
  view.focus();
  return true;
}

/** Inserts a block on its own line(s) at the cursor. */
export function insertBlock(view, text, cursorOffset) {
  const r = view.state.selection.main, doc = view.state.doc;
  const line = doc.lineAt(r.from);
  const emptyLine = !line.text.trim();
  const from = emptyLine ? line.from : line.to;
  const before = emptyLine ? (line.number > 1 && doc.line(line.number - 1).text.trim() ? "\n" : "") : "\n\n";
  const after = line.number < doc.lines && doc.line(line.number + 1).text.trim() ? "\n" : "";
  const insert = before + text + after;
  const to = emptyLine ? line.to : line.to;
  view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + before.length + (cursorOffset ?? text.length) }, scrollIntoView: true, userEvent: "input.block" });
  view.focus();
}

export const FORMATS = {
  bold: (v) => wrapSel(v, "**", "**", t("fmt.boldText")),
  italic: (v) => wrapSel(v, "*", "*", t("fmt.italicText")),
  strike: (v) => wrapSel(v, "~~", "~~", ""),
  code: (v) => wrapSel(v, "`", "`", "code"),
  highlight: (v) => wrapSel(v, "==", "==", ""),
  mark: (v) => wrapSel(v, "==", "==", ""),
  link: (v) => { const r = v.state.selection.main; const sel = v.state.sliceDoc(r.from, r.to); if (/^https?:\/\//.test(sel)) return wrapSel(v, "[", `](${sel})`, ""); return wrapSel(v, "[", "](https://)", t("fmt.linkText")); },
  wikilink: (v) => wrapSel(v, "[[", "]]", ""),
  h1: (v) => setLinePrefix(v, "# "),
  h2: (v) => setLinePrefix(v, "## "),
  h3: (v) => setLinePrefix(v, "### "),
  bullet: (v) => setLinePrefix(v, "- "),
  numbered: (v) => setLinePrefix(v, "1. "),
  task: (v) => setLinePrefix(v, "- [ ] "),
  quote: (v) => setLinePrefix(v, "> "),
};

// ------------------------------------------------------------------ slash menu

export function slashItems() {
  const today = new Date();
  const iso = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
  return [
    { id: "h1", icon: "format_h1", label: t("slash.h1"), keys: "h1 heading baslik", line: "# " },
    { id: "h2", icon: "format_h2", label: t("slash.h2"), keys: "h2 heading baslik", line: "## " },
    { id: "h3", icon: "format_h3", label: t("slash.h3"), keys: "h3 heading baslik", line: "### " },
    { id: "bullet", icon: "format_list_bulleted", label: t("slash.bullet"), keys: "list liste madde", line: "- " },
    { id: "numbered", icon: "format_list_numbered", label: t("slash.numbered"), keys: "numbered list sira", line: "1. " },
    { id: "task", icon: "checklist", label: t("slash.task"), keys: "todo task yapilacak gorev check", line: "- [ ] " },
    { id: "quote", icon: "format_quote", label: t("slash.quote"), keys: "quote alinti", line: "> " },
    { id: "table", icon: "table", label: t("slash.table"), keys: "table tablo database veritabani status durum", block: () => newTableMarkdown() },
    { id: "chart", icon: "bar_chart", label: t("slash.chart"), keys: "chart grafik graph plot", block: () => "```chart\ntype: bar\ntitle: \nx: \ny: count\ntable: \n```", cursor: 25 },
    { id: "callout", icon: "lightbulb", label: t("slash.callout"), keys: "callout note uyari not bilgi", block: () => `> [!note] ${t("slash.calloutTitle")}\n> `, cursor: null },
    { id: "toggle", icon: "expand_circle_down", label: t("slash.toggle"), keys: "toggle details fold katla acilir", block: () => `> [!note]- ${t("slash.toggleTitle")}\n> `, cursor: null },
    { id: "code", icon: "code", label: t("slash.code"), keys: "code kod snippet", block: () => "```\n\n```", cursor: 4 },
    { id: "html", icon: "web", label: t("slash.html"), keys: "html design tasarim artifact web", block: () => "```html\n<div style=\"font-family:system-ui;padding:24px\">\n  <h2>Merhaba</h2>\n</div>\n```", cursor: 8 },
    { id: "embed", icon: "smart_display", label: t("slash.embed"), keys: "embed video youtube gom iframe", block: () => "```embed\nhttps://\n```", cursor: 17 },
    { id: "mermaid", icon: "account_tree", label: t("slash.diagram"), keys: "diagram mermaid flow sema akis", block: () => "```mermaid\nflowchart LR\n  A[Başla] --> B[Bitir]\n```", cursor: 11 },
    { id: "math", icon: "functions", label: t("slash.math"), keys: "math formul latex katex", block: () => "$$\n\n$$", cursor: 3 },
    { id: "divider", icon: "horizontal_rule", label: t("slash.divider"), keys: "divider hr ayrac cizgi", block: () => "---\n" },
    { id: "date", icon: "calendar_month", label: t("slash.date"), keys: "date today tarih bugun", inline: () => `@${iso} ` },
    { id: "mention", icon: "alternate_email", label: t("slash.mention"), keys: "mention person kisi bahset", inline: () => "@[[", after: "]]" },
    { id: "link", icon: "add_link", label: t("slash.link"), keys: "link note not baglanti wikilink", inline: () => "[[", after: "]]" },
    { id: "base", icon: "dataset", label: t("slash.base"), keys: "base query sorgu", run: "base" },
    { id: "template", icon: "note_stack", label: t("slash.template"), keys: "template sablon", run: "template" },
    { id: "attach", icon: "attach_file", label: t("slash.attach"), keys: "file image upload dosya resim", run: "attach" },
  ];
}

const fold = (s) => s.toLocaleLowerCase(LANG).normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/ı/g, "i");

function slashPlugin() {
  let box = null, state = null;
  const close = () => { box?.remove(); box = null; state = null; };
  const apply = (view, item) => {
    const { from } = state;
    const to = view.state.selection.main.head;
    close();
    view.dispatch({ changes: { from, to, insert: "" } });
    if (item.line) {
      const l = view.state.doc.lineAt(from);
      view.dispatch({ changes: { from: l.from, to: l.from, insert: item.line }, selection: { anchor: from + item.line.length }, userEvent: "input.slash" });
    } else if (item.block) {
      const text = item.block();
      insertBlock(view, text, item.cursor === null ? text.length : item.cursor);
    } else if (item.inline) {
      const ins = item.inline() + (item.after || "");
      view.dispatch({ changes: { from, to: from, insert: ins }, selection: { anchor: from + item.inline().length }, userEvent: "input.slash" });
      if (item.after) setTimeout(() => hooks.afterInsert?.(), 0);
    } else if (item.run) hooks.slashCommand?.(item.run);
    view.focus();
  };
  const draw = (view) => {
    const q = fold(state.query);
    const items = slashItems().filter((it) => !q || fold(it.label).includes(q) || it.keys.includes(q));
    state.items = items;
    state.active = Math.min(state.active, Math.max(0, items.length - 1));
    if (!items.length) return close();
    if (!box) { box = document.createElement("div"); box.className = "menu slash-menu"; document.body.append(box); box.addEventListener("mousedown", (e) => { e.preventDefault(); const b = e.target.closest("button"); if (b) apply(view, state.items[+b.dataset.i]); }); }
    box.innerHTML = `<div class="slash-head label-small">${esc(t("slash.title"))}</div>` + items.map((it, i) => `<button type="button" data-i="${i}" class="${i === state.active ? "active" : ""}">${I(it.icon)}<span>${esc(it.label)}</span></button>`).join("");
    const c = view.coordsAtPos(state.from);
    if (!c) return;
    const h = box.offsetHeight;
    box.style.left = Math.min(c.left, innerWidth - box.offsetWidth - 8) + "px";
    box.style.top = (c.bottom + h > innerHeight - 8 ? Math.max(8, c.top - h - 4) : c.bottom + 4) + "px";
    box.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  };
  return [
    EditorView.updateListener.of((u) => {
      if (!u.docChanged && !u.selectionSet) return;
      const sel = u.state.selection.main;
      if (!sel.empty) return close();
      const line = u.state.doc.lineAt(sel.head);
      const before = line.text.slice(0, sel.head - line.from);
      const m = /(^|\s)\/([\p{L}\p{N}]{0,20})$/u.exec(before);
      const typed = u.transactions.some((tr) => tr.isUserEvent("input.type"));
      if (!m || (!state && !typed)) return close();
      if (/^\s*```/.test(line.text) || u.state.doc.sliceString(0, sel.head).split("```").length % 2 === 0) return close();
      const from = sel.head - m[2].length - 1;
      if (state && state.from !== from) return close();
      state = { from, query: m[2], active: state?.active || 0 };
      draw(u.view);
    }),
    Prec.highest(keymap.of([
      { key: "ArrowDown", run: (v) => { if (!state) return false; state.active = (state.active + 1) % state.items.length; draw(v); return true; } },
      { key: "ArrowUp", run: (v) => { if (!state) return false; state.active = (state.active + state.items.length - 1) % state.items.length; draw(v); return true; } },
      { key: "Enter", run: (v) => { if (!state) return false; apply(v, state.items[state.active]); return true; } },
      { key: "Tab", run: (v) => { if (!state) return false; apply(v, state.items[state.active]); return true; } },
      { key: "Escape", run: () => { if (!state) return false; close(); return true; } },
    ])),
    EditorView.domEventHandlers({ blur: () => { setTimeout(close, 120); } }),
  ];
}

// ------------------------------------------------------------------ selection bubble

function bubblePlugin() {
  let box = null, timer = 0;
  const hide = () => { if (box) box.hidden = true; };
  const show = (view) => {
    const r = view.state.selection.main;
    if (r.empty || !view.hasFocus) return hide();
    if (!box) {
      box = document.createElement("div");
      box.className = "fmt-bubble";
      const B = (id, icon, title) => `<button type="button" data-f="${id}" title="${esc(title)}">${I(icon)}</button>`;
      box.innerHTML = B("bold", "format_bold", t("fmt.bold")) + B("italic", "format_italic", t("fmt.italic")) + B("strike", "format_strikethrough", t("fmt.strike")) + B("code", "code", t("fmt.code")) + B("link", "link", t("fmt.link")) + B("wikilink", "add_link", t("fmt.wikilink")) + `<span class="sep"></span>` + B("h2", "title", t("fmt.heading")) + B("bullet", "format_list_bulleted", t("fmt.list")) + B("quote", "format_quote", t("fmt.quote")) + `<span class="sep"></span>` + B("comment", "add_comment", t("comments.add")) + B("suggest", "rate_review", t("sugg.make"));
      box.addEventListener("mousedown", (e) => e.preventDefault());
      box.addEventListener("click", (e) => {
        const b = e.target.closest("button"); if (!b) return;
        const f = b.dataset.f;
        if (f === "comment" || f === "suggest") {
          const r = view.state.selection.main, text = view.state.doc.toString();
          hooks[f === "comment" ? "onComment" : "onSuggest"]?.({ quote: text.slice(r.from, r.to), prefix: text.slice(Math.max(0, r.from - 32), r.from), suffix: text.slice(r.to, r.to + 32), from: r.from, to: r.to });
          hide();
          return;
        }
        FORMATS[f]?.(view);
      });
      document.body.append(box);
    }
    box.hidden = false;
    const a = view.coordsAtPos(r.from), b = view.coordsAtPos(r.to);
    if (!a || !b) return hide();
    const x = Math.min(Math.max(8, (a.left + b.left) / 2 - box.offsetWidth / 2), innerWidth - box.offsetWidth - 8);
    const y = a.top - box.offsetHeight - 8;
    box.style.left = x + "px";
    box.style.top = (y < 8 ? b.bottom + 8 : y) + "px";
  };
  return [
    EditorView.updateListener.of((u) => {
      if (!u.selectionSet && !u.focusChanged && !u.docChanged) return;
      clearTimeout(timer);
      if (u.state.selection.main.empty) return hide();
      timer = setTimeout(() => show(u.view), 180);
    }),
    EditorView.domEventHandlers({ blur: () => { setTimeout(hide, 150); }, scroll: hide }),
  ];
}

// ------------------------------------------------------------------ the editor

/** Creates the editor in `parent`. */
export function createEditor(parent, opts = {}) {
  hooks = opts;
  if (opts.icon) iconFn = opts.icon;
  const listeners = { input: [], keydown: [], blur: [], paste: [], dragover: [], drop: [], focus: [] };
  const spell = new Compartment(), readOnly = new Compartment();

  const extensions = () => [
    CM.history(),
    CM.drawSelection(),
    CM.dropCursor(),
    CM.highlightSpecialChars(),
    EditorState.allowMultipleSelections.of(true),
    CM.markdown({ base: CM.markdownLanguage, extensions: [CM.GFM] }),
    CM.syntaxHighlighting(hl),
    CM.closeBrackets(),
    CM.search({ top: true }),
    CM.highlightSelectionMatches(),
    EditorView.lineWrapping,
    EditorView.editorAttributes.of({ class: "mc-editor" }),
    meta,
    liveMode.of(opts.live === false ? SOURCE : LIVE),
    spell.of(EditorView.contentAttributes.of({ spellcheck: opts.spellcheck ? "true" : "false", autocapitalize: "sentences", autocorrect: "on" })),
    readOnly.of(EditorState.readOnly.of(false)),
    CM.placeholder(t("editor.placeholder")),
    Prec.highest(EditorView.domEventHandlers({
      keydown: (e) => { for (const f of listeners.keydown) f(e); return e.defaultPrevented; },
      paste: (e) => { for (const f of listeners.paste) f(e); return e.defaultPrevented; },
      dragover: (e) => { for (const f of listeners.dragover) f(e); return false; },
      drop: (e) => { for (const f of listeners.drop) f(e); return e.defaultPrevented; },
      mousedown: (e, view) => {
        // Rendered links open on a plain click; Ctrl/⌘-click (or a click on raw source) edits.
        const el = e.target.closest?.(".cm-wikilink, .cm-link, .cm-tag, .cm-date, .cm-comment");
        if (!el || e.button !== 0) return false;
        if (el.classList.contains("cm-comment")) { hooks.onCommentClick?.(+el.dataset.comment); return false; }
        if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return false;
        const lineActive = (() => { const pos = view.posAtDOM(el); const n = view.state.doc.lineAt(pos).number; return view.hasFocus && view.state.selection.ranges.some((r) => view.state.doc.lineAt(r.head).number === n); })();
        if (lineActive && !el.classList.contains("cm-date") && !el.classList.contains("cm-tag")) return false;
        e.preventDefault();
        if (el.classList.contains("cm-wikilink")) hooks.openLink?.(el.dataset.target);
        else if (el.classList.contains("cm-link")) hooks.openUrl?.(el.dataset.href);
        else if (el.classList.contains("cm-tag")) hooks.openTag?.(el.dataset.tag);
        else if (el.classList.contains("cm-date")) hooks.openDate?.(el.dataset.date);
        return true;
      },
    })),
    keymap.of([
      { key: "Mod-b", run: FORMATS.bold },
      { key: "Mod-i", run: FORMATS.italic },
      { key: "Mod-Shift-x", run: FORMATS.strike },
      { key: "Mod-e", run: () => false },
      { key: "Mod-Alt-1", run: FORMATS.h1 },
      { key: "Mod-Alt-2", run: FORMATS.h2 },
      { key: "Mod-Alt-3", run: FORMATS.h3 },
      { key: "Mod-Shift-7", run: FORMATS.numbered },
      { key: "Mod-Shift-8", run: FORMATS.bullet },
      { key: "Mod-Shift-9", run: FORMATS.task },
      { key: "Mod-Alt-m", run: (v) => { const r = v.state.selection.main; if (r.empty) return false; const text = v.state.doc.toString(); hooks.onComment?.({ quote: text.slice(r.from, r.to), prefix: text.slice(Math.max(0, r.from - 32), r.from), suffix: text.slice(r.to, r.to + 32) }); return true; } },
      ...CM.markdownKeymap,
      ...CM.closeBracketsKeymap,
      ...CM.searchKeymap,
      ...CM.historyKeymap,
      CM.indentWithTab,
      ...CM.defaultKeymap,
    ]),
    slashPlugin(),
    bubblePlugin(),
    EditorView.updateListener.of((u) => {
      if (u.focusChanged) {
        const v = u.view;
        setTimeout(() => v.dispatch({ effects: setFocus.of(v.hasFocus) }), 0);
        for (const f of listeners[u.view.hasFocus ? "focus" : "blur"]) f();
      }
      if (u.docChanged && !u.transactions.some((tr) => tr.annotation(programmatic))) for (const f of listeners.input) f();
    }),
  ];

  const view = new EditorView({ parent, state: EditorState.create({ doc: "", extensions: extensions() }) });

  const adapter = {
    view,
    get value() { return view.state.doc.toString(); },
    set value(v) {
      // Minimal change, so undo history and scroll position survive.
      const cur = view.state.doc.toString();
      if (cur === v) return;
      let a = 0;
      while (a < cur.length && a < v.length && cur[a] === v[a]) a++;
      let b = 0;
      while (b < cur.length - a && b < v.length - a && cur[cur.length - 1 - b] === v[v.length - 1 - b]) b++;
      view.dispatch({ changes: { from: a, to: cur.length - b, insert: v.slice(a, v.length - b) }, annotations: programmatic.of(true) });
    },
    /** Shows another note: new history, cursor at the start. */
    load(text, notes) {
      view.setState(EditorState.create({ doc: text, extensions: extensions() }));
      if (notes) view.dispatch({ effects: setNotes.of(notes) });
    },
    get selectionStart() { return view.state.selection.main.from; },
    get selectionEnd() { return view.state.selection.main.to; },
    set selectionStart(v) { this.setSelectionRange(v, Math.max(v, this.selectionEnd)); },
    set selectionEnd(v) { this.setSelectionRange(Math.min(this.selectionStart, v), v); },
    setSelectionRange(a, b = a) {
      const n = view.state.doc.length;
      view.dispatch({ selection: { anchor: Math.min(a, n), head: Math.min(b, n) }, scrollIntoView: true });
    },
    setRangeText(text, s, e, mode = "preserve") {
      const sel = mode === "end" ? { anchor: s + text.length } : mode === "select" ? { anchor: s, head: s + text.length } : mode === "start" ? { anchor: s } : undefined;
      view.dispatch({ changes: { from: s, to: e, insert: text }, selection: sel, userEvent: "input" });
    },
    insert(text, selectFrom, selectTo) {
      const r = view.state.selection.main;
      const sel = selectFrom === undefined ? { anchor: r.from + text.length } : { anchor: r.from + selectFrom, head: r.from + (selectTo ?? selectFrom) };
      view.dispatch({ changes: { from: r.from, to: r.to, insert: text }, selection: sel, scrollIntoView: true, userEvent: "input" });
      view.focus();
    },
    insertBlock: (text, cur) => insertBlock(view, text, cur),
    format: (name) => FORMATS[name]?.(view),
    focus() { view.focus(); },
    blur() { view.contentDOM.blur(); },
    hasFocus: () => view.hasFocus,
    addEventListener(type, fn) { (listeners[type] ||= []).push(fn); },
    get scrollTop() { return view.scrollDOM.scrollTop; },
    set scrollTop(v) { view.scrollDOM.scrollTop = v; },
    get scrollLeft() { return view.scrollDOM.scrollLeft; },
    get clientWidth() { return view.contentDOM.clientWidth; },
    getBoundingClientRect: () => view.scrollDOM.getBoundingClientRect(),
    coordsAt: (pos) => view.coordsAtPos(Math.min(pos, view.state.doc.length)),
    setNotes(notes) { view.dispatch({ effects: setNotes.of(notes) }); },
    redraw() { view.dispatch({ effects: refresh.of(null) }); },
    setLive(on) { view.dispatch({ effects: liveMode.reconfigure(on ? LIVE : SOURCE) }); },
    setSpellcheck(on) { view.dispatch({ effects: spell.reconfigure(EditorView.contentAttributes.of({ spellcheck: on ? "true" : "false", autocapitalize: "sentences", autocorrect: "on" })) }); },
    setReadOnly(on) { view.dispatch({ effects: readOnly.reconfigure(EditorState.readOnly.of(on)) }); },
    /** Scrolls to the n-th (0-based) line and puts the cursor there. */
    gotoLine(n, focus = true) {
      const l = view.state.doc.line(Math.max(1, Math.min(n + 1, view.state.doc.lines)));
      view.dispatch({ selection: { anchor: l.from }, effects: EditorView.scrollIntoView(l.from, { y: "start", yMargin: 80 }) });
      if (focus) view.focus();
    },
    /** Selects the text of a comment's quote, scrolling to it. */
    reveal(c) {
      const text = view.state.doc.toString(), i = findQuote(text, c);
      if (i < 0) return false;
      view.dispatch({ selection: { anchor: i, head: i + c.quote.length }, effects: EditorView.scrollIntoView(i, { y: "center" }) });
      return true;
    },
    openSearch() { CM.openSearchPanel(view); },
    undo: () => CM.undo(view),
    redo: () => CM.redo(view),
  };
  return adapter;
}
