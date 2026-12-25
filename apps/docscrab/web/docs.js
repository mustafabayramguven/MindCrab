// Docs-style features of the note view: comment threads, suggested edits,
// outline, sub-page tabs, icon & cover, share links, export, HTML artifacts
// and the live event stream (instant updates when an AI or another device edits).

import { findTables, tableJson, artifactFrame } from "/blocks.js";

const REACTIONS = ["👍", "✅", "❤️", "👀", "🎉"];

export function createDocs(ctx) {
  const { $, $$, esc, api, t, toast, fail, I, go, S, ed, fmtTime, fmtFull, stem, dirOf, encPath, dialogPrompt, copy, openMenu, loadTree, loadPanel, setPanel, panelOpen, onEdit, renderPreview, enhance, resolveName, poll, renderProps } = ctx;
  const D = { path: null, comments: [], suggestions: [], showResolved: false, composing: null, focus: null };

  const who = (a) => (a === "web" ? t("comments.you") : a.startsWith("mcp:") ? a.slice(4) : a);
  const isAi = (a) => a.startsWith("mcp:");
  const avatar = (a) => `<span class="avatar${isAi(a) ? " ai" : ""}">${isAi(a) ? I("smart_toy") : esc(who(a).slice(0, 1).toUpperCase())}</span>`;

  // ------------------------------------------------------------------ data
  async function loadNotes(path = S.path) {
    if (!path) return;
    try {
      const [c, s] = await Promise.all([
        api("GET", `/api/comments?path=${encodeURIComponent(path)}&resolved=1`),
        api("GET", `/api/suggestions?path=${encodeURIComponent(path)}`),
      ]);
      if (path !== S.path) return;
      D.path = path;
      D.comments = c.comments;
      D.suggestions = s.suggestions;
      ed.setNotes({ comments: D.comments, suggestions: D.suggestions });
      badge();
      if (panelOpen() && S.tab === "comments") renderComments($("#panel-body"));
    } catch (e) { if (e.status !== 0 && e.status !== 404) fail(e); }
  }

  function badge() {
    const open = D.comments.filter((c) => !c.parent && !c.resolved).length;
    const pend = D.suggestions.filter((s) => s.status === "pending").length;
    const n = open + pend;
    const b = $("#comments-badge");
    if (b) { b.hidden = !n; b.textContent = n; }
    const tab = $('.tabs [data-tab="comments"] .tab-count');
    if (tab) { tab.textContent = n || ""; }
  }

  function onOpen(note) {
    D.comments = [];
    D.suggestions = [];
    D.composing = null;
    ed.setNotes({});
    renderHeader(note);
    loadNotes(note.path);
  }

  // ------------------------------------------------------------------ comments panel
  function renderComments(body) {
    if (!S.path) return;
    const roots = D.comments.filter((c) => !c.parent && (D.showResolved || !c.resolved));
    const text = ed.value;
    const pend = D.suggestions.filter((s) => s.status === "pending" || s.status === "stale");
    const thread = (c) => {
      const replies = D.comments.filter((r) => r.parent === c.id);
      const detached = c.quote && !text.includes(c.quote);
      const item = (x, root) => `<div class="cmt" data-id="${x.id}">
          <div class="cmt-head">${avatar(x.author)}<b>${esc(who(x.author))}</b><span class="muted" title="${esc(fmtFull(x.ts))}">${esc(fmtTime(x.ts))}${x.edited ? " · " + esc(t("comments.edited")) : ""}</span>
          ${root ? `<button type="button" class="icon-btn small" data-act="resolve" title="${esc(c.resolved ? t("comments.reopen") : t("comments.resolve"))}">${I(c.resolved ? "undo" : "check_circle")}</button>` : ""}
          <button type="button" class="icon-btn small" data-act="menu" title="${esc(t("action.more"))}">${I("more_vert")}</button></div>
          <div class="cmt-body">${esc(x.body).replace(/\n/g, "<br>")}</div>
          <div class="cmt-react">${x.reactions.map(([e, ws]) => `<button type="button" class="react${ws.includes("web") ? " on" : ""}" data-emoji="${esc(e)}" title="${esc(ws.map(who).join(", "))}">${esc(e)} ${ws.length}</button>`).join("")}<button type="button" class="react add" data-act="react">${I("add_reaction")}</button></div>
        </div>`;
      return `<div class="thread${c.resolved ? " resolved" : ""}${D.focus === c.id ? " focus" : ""}" data-thread="${c.id}">
        ${c.quote ? `<blockquote class="cmt-quote${detached ? " detached" : ""}" data-act="reveal" title="${esc(detached ? t("comments.detached") : t("comments.reveal"))}">${esc(c.quote.length > 160 ? c.quote.slice(0, 157) + "…" : c.quote)}</blockquote>` : `<div class="cmt-quote whole muted">${esc(t("comments.whole"))}</div>`}
        ${item(c, true)}${replies.map((r) => item(r, false)).join("")}
        ${c.resolved ? `<div class="muted small">${esc(t("comments.resolvedBy", { who: who(c.resolved_by || "") }))}</div>` : `<form class="reply"><textarea rows="1" placeholder="${esc(t("comments.reply"))}"></textarea><button class="icon-btn small" type="submit">${I("send")}</button></form>`}
      </div>`;
    };
    const composer = D.composing ? `<form class="thread composer" id="cmt-new">
        ${D.composing.quote ? `<blockquote class="cmt-quote">${esc(D.composing.quote.slice(0, 200))}</blockquote>` : `<div class="cmt-quote whole muted">${esc(t("comments.whole"))}</div>`}
        <textarea rows="3" placeholder="${esc(t("comments.placeholder"))}" required></textarea>
        <div class="row-actions"><button type="button" class="btn text" data-act="cancel">${esc(t("action.cancel"))}</button><button type="submit" class="btn filled">${I("send")}${esc(t("comments.post"))}</button></div>
      </form>` : "";
    const sugg = pend.length ? `<div class="panel-section"><h4>${esc(t("sugg.title"))}<span>${pend.length}</span></h4>${pend.map((s) => `<div class="sugg-card${s.status === "stale" ? " stale" : ""}" data-sugg="${s.id}">
        <div class="cmt-head">${avatar(s.author)}<b>${esc(who(s.author))}</b><span class="muted">${esc(fmtTime(s.ts))}</span></div>
        ${s.reason ? `<div class="sugg-reason">${esc(s.reason)}</div>` : ""}
        <div class="sugg-diff"><del>${esc(s.old)}</del><ins>${esc(s.new)}</ins></div>
        ${s.status === "stale" ? `<div class="muted small">${esc(t("sugg.stale"))}</div><div class="row-actions"><button class="btn text" data-act="reject">${esc(t("sugg.dismiss"))}</button></div>` : `<div class="row-actions"><button class="btn text" data-act="reject">${I("close")}${esc(t("sugg.reject"))}</button><button class="btn tonal" data-act="accept">${I("check")}${esc(t("sugg.accept"))}</button></div>`}
      </div>`).join("")}</div>` : "";
    const resolvedCount = D.comments.filter((c) => !c.parent && c.resolved).length;
    body.innerHTML = `<div class="cmt-toolbar"><button type="button" class="btn tonal small" data-act="new">${I("add_comment")}${esc(t("comments.new"))}</button>
        ${resolvedCount ? `<label class="switch-row label-medium"><input type="checkbox" id="show-resolved" ${D.showResolved ? "checked" : ""}><span class="switch"></span><span>${esc(t("comments.showResolved"))} (${resolvedCount})</span></label>` : ""}</div>
      ${composer}${sugg}
      <div class="threads">${roots.map(thread).join("") || (D.composing || pend.length ? "" : `<p class="panel-empty">${esc(t("comments.none"))}</p>`)}</div>`;
    body.querySelector("#cmt-new textarea")?.focus();
    body.querySelectorAll(".reply textarea").forEach((ta) => ta.addEventListener("input", () => { ta.style.height = "auto"; ta.style.height = ta.scrollHeight + "px"; }));
    if (D.focus) body.querySelector(`[data-thread="${D.focus}"]`)?.scrollIntoView({ block: "nearest" });
  }

  async function act(fn) { try { await fn(); } catch (e) { fail(e); } await loadNotes(); }

  function panelClick(e) {
    if (S.tab !== "comments") return;
    const body = $("#panel-body");
    const b = e.target.closest("[data-act], [data-emoji]");
    if (!b) return;
    const th = b.closest("[data-thread]"), cm = b.closest("[data-id]"), sg = b.closest("[data-sugg]");
    const id = cm ? +cm.dataset.id : th ? +th.dataset.thread : null;
    switch (b.dataset.act) {
      case "new": D.composing = { quote: "", prefix: "", suffix: "" }; renderComments(body); return;
      case "cancel": D.composing = null; renderComments(body); return;
      case "reveal": { const c = D.comments.find((x) => x.id === +th.dataset.thread); if (c && !ed.reveal(c)) toast(t("comments.detached")); return; }
      case "resolve": { const c = D.comments.find((x) => x.id === id); return act(() => api("POST", `/api/comments/${id}/resolve`, { resolved: !c.resolved })); }
      case "react": {
        return openMenu(b, REACTIONS.map((r) => ({ label: r, run: () => act(() => api("POST", `/api/comments/${id}/react`, { emoji: r })) })));
      }
      case "menu": {
        const c = D.comments.find((x) => x.id === id);
        const items = [];
        if (c?.author === "web") items.push({ icon: "edit", label: t("action.edit"), run: async () => { const v = await dialogPrompt({ title: t("comments.edit"), value: c.body, ok: t("action.save") }); if (v) act(() => api("PUT", `/api/comments/${id}`, { body: v })); } });
        items.push({ icon: "content_copy", label: t("action.copy"), run: () => copy(c.body) });
        items.push("-", { icon: "delete", label: t("action.delete"), danger: true, run: () => act(() => api("DELETE", `/api/comments/${id}`)) });
        return openMenu(b, items);
      }
      case "accept": return decideSuggestion(+sg.dataset.sugg, true);
      case "reject": return decideSuggestion(+sg.dataset.sugg, false);
    }
    if (b.dataset.emoji) return act(() => api("POST", `/api/comments/${id}/react`, { emoji: b.dataset.emoji }));
  }

  async function panelSubmit(e) {
    if (S.tab !== "comments") return;
    e.preventDefault();
    const f = e.target;
    const ta = f.querySelector("textarea");
    const text = ta.value.trim();
    if (!text) return;
    ta.disabled = true;
    if (f.id === "cmt-new") {
      const c = D.composing;
      D.composing = null;
      await act(() => api("POST", "/api/comments", { path: S.path, quote: c.quote, prefix: c.prefix, suffix: c.suffix, body: text }));
    } else {
      const root = +f.closest("[data-thread]").dataset.thread;
      await act(() => api("POST", "/api/comments", { parent: root, body: text }));
    }
  }

  function openCommentsTab() {
    S.tab = "comments";
    $$(".tabs [role=tab]").forEach((x) => x.classList.toggle("active", x.dataset.tab === "comments"));
    if (!panelOpen()) setPanel(true); else loadPanel();
  }

  async function newComment(sel) {
    if (!S.path) return;
    if (S.dirty) await ctx.save();
    D.composing = { quote: (sel?.quote || "").trim().slice(0, 2000), prefix: sel?.prefix || "", suffix: sel?.suffix || "" };
    if (D.composing.quote !== (sel?.quote || "").slice(0, 2000)) { D.composing.prefix = ""; D.composing.suffix = ""; }
    openCommentsTab();
  }

  function commentOnSelection() {
    const a = ed.selectionStart, b = ed.selectionEnd, v = ed.value;
    newComment(a === b ? null : { quote: v.slice(a, b), prefix: v.slice(Math.max(0, a - 32), a), suffix: v.slice(b, b + 32) });
  }

  async function newSuggestion(sel) {
    if (!sel?.quote) return;
    if (S.dirty) await ctx.save();
    const v = await dialogPrompt({ title: t("sugg.make"), text: sel.quote.length > 200 ? sel.quote.slice(0, 197) + "…" : sel.quote, label: t("sugg.newText"), value: sel.quote, ok: t("sugg.propose") });
    if (v === null || v === undefined || v === sel.quote) return;
    await act(() => api("POST", "/api/suggestions", { path: S.path, old: sel.quote, new: v }));
    openCommentsTab();
  }

  function showComment(id) {
    D.focus = id;
    openCommentsTab();
    setTimeout(() => { D.focus = null; }, 1500);
  }

  async function decideSuggestion(id, accept) {
    if (S.dirty) await ctx.save();
    try {
      await api("POST", `/api/suggestions/${id}/${accept ? "accept" : "reject"}`);
      toast(t(accept ? "sugg.accepted" : "sugg.rejected"));
      if (accept) await poll(true);
    } catch (e) { fail(e); }
    await loadNotes();
  }

  // ------------------------------------------------------------------ outline
  function outline() {
    const lines = ed.value.split("\n");
    const out = [];
    let fence = null, i = 0;
    if (/^---\s*$/.test(lines[0] || "")) { const e = lines.findIndex((l, k) => k > 0 && /^(---|\.\.\.)\s*$/.test(l)); if (e > 0) i = e + 1; }
    for (; i < lines.length; i++) {
      const l = lines[i], tl = l.trimStart();
      if (fence) { if (tl.startsWith(fence)) fence = null; continue; }
      if (tl.startsWith("```") || tl.startsWith("~~~")) { fence = tl.slice(0, 3); continue; }
      const m = /^(#{1,6})\s+(.+?)\s*#*\s*$/.exec(l);
      if (m) out.push({ line: i, level: m[1].length, text: m[2].replace(/[*_`]|\[\[|\]\]/g, "") });
    }
    return out;
  }
  function renderOutline(body) {
    const o = outline();
    const min = Math.min(...o.map((h) => h.level), 6);
    const tables = findTables(ed.value);
    body.innerHTML = (o.length ? `<div class="outline">${o.map((h) => `<a class="outline-item lvl${h.level - min}" data-line="${h.line}">${esc(h.text)}</a>`).join("")}</div>` : `<p class="panel-empty">${esc(t("outline.none"))}</p>`)
      + (tables.length ? `<div class="panel-section"><h4>${esc(t("outline.tables"))}<span>${tables.length}</span></h4>${tables.map((x) => `<a class="outline-item" data-line="${x.start}">${I("table")} ${esc(x.id || x.header.slice(0, 3).join(" · "))} <span class="muted">(${x.rows.length})</span></a>`).join("")}</div>` : "");
  }

  // ------------------------------------------------------------------ header: icon, cover, tabs
  const FM = /^---\r?\n([\s\S]*?)\r?\n(---|\.\.\.)\r?\n?/;
  function setFm(key, value) {
    let v = ed.value;
    const line = value === null ? null : `${key}: ${/^[\w./ -]+$/u.test(value) && !/^\s|\s$/.test(value) ? value : JSON.stringify(value)}`;
    const m = FM.exec(v);
    if (m) {
      const lines = m[1].split("\n");
      const i = lines.findIndex((l) => new RegExp(`^${key}\\s*:`).test(l));
      if (i >= 0) { if (line === null) lines.splice(i, 1); else lines[i] = line; } else if (line !== null) lines.push(line);
      const fm = lines.filter((l, k) => l.trim() || k < lines.length - 1).join("\n");
      v = (fm.trim() ? `---\n${fm}\n---\n` : "") + v.slice(m[0].length);
    } else if (line !== null) v = `---\n${line}\n---\n` + v;
    ed.value = v;
    onEdit();
    renderProps();
    renderHeader();
  }
  function fmValue(key) {
    const m = FM.exec(ed.value);
    if (!m) return null;
    const l = m[1].split("\n").find((x) => new RegExp(`^${key}\\s*:`).test(x));
    if (!l) return null;
    let v = l.replace(new RegExp(`^${key}\\s*:\\s*`), "").trim();
    if (/^["'].*["']$/.test(v)) { try { v = JSON.parse(v.replace(/^'|'$/g, '"')); } catch { v = v.slice(1, -1); } }
    return v || null;
  }

  function tabNotes(path) {
    // A note "X.md" with a folder "X/" next to it: the folder's notes are its tabs.
    const own = path.replace(/\.md$/i, "");
    let parent = path, kids = S.notes.filter((n) => dirOf(n.path) === own);
    if (!kids.length) {
      const dir = dirOf(path);
      if (dir && S.notes.some((n) => n.path === dir + ".md")) { parent = dir + ".md"; kids = S.notes.filter((n) => dirOf(n.path) === dir); }
    }
    if (!kids.length) return null;
    const coll = new Intl.Collator(ctx.LANG, { numeric: true });
    return { parent, kids: kids.sort((a, b) => coll.compare(stem(a.path), stem(b.path))) };
  }

  function renderHeader(note = S.note) {
    const head = $("#doc-head");
    if (!head || !note) return;
    const icon = fmValue("icon"), cover = fmValue("cover");
    const coverUrl = cover ? (/^https:\/\//.test(cover) ? cover : (() => { const p = resolveName(cover.replace(/^\[\[|\]\]$/g, "")); return p ? "/api/file/" + encPath(p) : null; })()) : null;
    const tabs = tabNotes(note.path);
    head.classList.toggle("has-cover", !!coverUrl);
    head.innerHTML = `${coverUrl ? `<div class="doc-cover"><button type="button" class="btn tonal small" data-h="cover">${I("image")}${esc(t("head.changeCover"))}</button></div>` : ""}
      <div class="doc-meta">
        ${icon ? `<button type="button" class="doc-icon" data-h="icon" title="${esc(t("head.changeIcon"))}">${esc(icon)}</button>` : ""}
        <div class="doc-add">${icon ? "" : `<button type="button" class="btn text small" data-h="icon">${I("mood")}${esc(t("head.addIcon"))}</button>`}${coverUrl ? "" : `<button type="button" class="btn text small" data-h="cover">${I("image")}${esc(t("head.addCover"))}</button>`}</div>
      </div>
      ${tabs ? `<div class="doc-tabs" role="tablist">${[{ path: tabs.parent, main: true }, ...tabs.kids].map((n) => `<a class="doc-tab${n.path === note.path ? " on" : ""}" href="#/n/${encPath(n.path)}">${n.main ? I("home") : ""}${esc(n.main ? stem(n.path) : stem(n.path))}</a>`).join("")}<button type="button" class="doc-tab add" data-h="tab" title="${esc(t("head.addTab"))}">${I("add")}</button></div>` : ""}`;
    // Through the CSSOM, so nothing in the address can end the url() or the attribute.
    if (coverUrl) try { head.querySelector(".doc-cover").style.backgroundImage = `url(${JSON.stringify(new URL(coverUrl, location.href).href)})`; } catch {}
  }

  async function headClick(e) {
    const b = e.target.closest("[data-h]");
    if (!b || !S.path) return;
    const what = b.dataset.h;
    if (what === "icon") {
      const EMOJI = ["🦀", "📝", "📌", "💡", "🎬", "📚", "🧠", "🩺", "💪", "🎨", "🛠️", "🚀", "📅", "✅", "🎯", "🔥", "⭐", "🌱", "🎮", "🧪"];
      const cur = fmValue("icon");
      const box = document.createElement("div");
      box.className = "emoji-pick";
      box.innerHTML = EMOJI.map((x) => `<button type="button">${x}</button>`).join("") + `<input maxlength="8" placeholder="${esc(t("head.ownEmoji"))}">${cur ? `<button type="button" class="rm" title="${esc(t("action.delete"))}">${I("close")}</button>` : ""}`;
      openMenu(b, []);
      const menu = $("#menu");
      menu.replaceChildren(box);
      box.addEventListener("click", (ev) => { const x = ev.target.closest("button"); if (!x) return; $("#menu").hidden = true; setFm("icon", x.classList.contains("rm") ? null : x.textContent); });
      box.querySelector("input").addEventListener("keydown", (ev) => { if (ev.key === "Enter" && ev.target.value.trim()) { $("#menu").hidden = true; setFm("icon", ev.target.value.trim()); } });
    } else if (what === "cover") {
      const imgs = (S.files || []).filter((f) => /\.(png|jpe?g|webp|gif|avif)$/i.test(f));
      const items = imgs.slice(0, 30).map((f) => ({ icon: "image", label: f.split("/").pop(), run: () => setFm("cover", f) }));
      items.push("-", { icon: "upload", label: t("head.uploadCover"), run: () => {
        const inp = document.createElement("input");
        inp.type = "file"; inp.accept = "image/*";
        inp.onchange = async () => { const f = inp.files[0]; if (!f) return; try { const r = await api("POST", "/api/upload?name=" + encodeURIComponent(f.name), f, { raw: true }); await loadTree(); setFm("cover", r.path); } catch (er) { fail(er); } };
        inp.click();
      } });
      if (fmValue("cover")) items.push({ icon: "delete", label: t("head.removeCover"), danger: true, run: () => setFm("cover", null) });
      openMenu(b, items);
    } else if (what === "tab") {
      const own = (tabNotes(S.path)?.parent || S.path).replace(/\.md$/i, "");
      const name = await dialogPrompt({ title: t("head.addTab"), label: t("prompt.newNote"), value: t("head.newTab"), ok: t("action.create") });
      if (!name) return;
      try {
        const r = await api("POST", "/api/note", { path: `${own}/${name.replace(/[\\/]/g, "-")}.md`, content: `# ${name}\n\n` });
        await loadTree();
        go(r.path);
      } catch (er) { fail(er); }
    }
  }

  // ------------------------------------------------------------------ embeds, charts
  async function noteEmbed(el, target) {
    const [name, anchor] = target.split("#");
    const p = resolveName(name);
    el.className = "note-embed";
    if (!p || !/\.md$/i.test(p)) { el.innerHTML = `<span class="muted">${I("link_off")} ${esc(target)}</span>`; return; }
    el.innerHTML = `<a class="note-embed-title" href="#/n/${encPath(p)}">${I("subdirectory_arrow_right")}${esc(stem(p))}${anchor ? " › " + esc(anchor) : ""}</a><div class="markdown note-embed-body muted">…</div>`;
    try {
      const r = await api("GET", `/api/preview?path=${encodeURIComponent(p)}&anchor=${encodeURIComponent(anchor || "")}`);
      const b = el.querySelector(".note-embed-body");
      b.classList.remove("muted");
      b.innerHTML = r.html;
      enhance(b);
    } catch {}
  }

  async function chartData(spec) {
    const m = /^\[\[([^\]]+)\]\]\s*#?\s*(.*)$/.exec((spec.table || "").trim());
    if (!m) return null;
    const p = resolveName(m[1]);
    if (!p) return null;
    const r = await api("GET", "/api/table?path=" + encodeURIComponent(p));
    const w = m[2].trim();
    return r.tables.find((x) => x.id === w) || r.tables[+w || 0] || null;
  }

  // ------------------------------------------------------------------ artifacts
  async function showArtifact(path) {
    await ctx.showPage("artifact", path.split("/").pop());
    S.artifactPath = path;
    D.comments = []; D.suggestions = []; badge();
    $$("#tree .tree-row").forEach((r) => r.classList.toggle("on", r.dataset.artifact === path));
    const v = $("#page-view");
    const src = "/api/artifact/" + encPath(path);
    v.innerHTML = `<div class="artifact-page"><div class="artifact-bar">
        <span class="label-large">${I("web")} ${esc(path)}</span><span class="sp"></span>
        <button type="button" class="btn text" data-a="copy">${I("content_copy")}${esc(t("artifact.copyEmbed"))}</button>
        <button type="button" class="btn text" data-a="reload">${I("refresh")}${esc(t("artifact.reload"))}</button>
        <a class="btn tonal" href="${esc(src)}" target="_blank" rel="noopener">${I("open_in_new")}${esc(t("embed.open"))}</a></div></div>`;
    const frame = artifactFrame(src, path, 0);
    frame.querySelector(".frame-bar")?.remove();
    frame.classList.add("full");
    v.firstElementChild.append(frame);
    v.querySelector('[data-a="copy"]').onclick = () => copy(`![[${path}]]`);
    v.querySelector('[data-a="reload"]').onclick = () => { const f = v.querySelector("iframe"); f.src = f.src; };
  }

  // ------------------------------------------------------------------ share, export
  async function shareDialog() {
    if (!S.path) return;
    const path = S.path;
    const dlg = $("#docshare-dialog");
    const draw = async () => {
      const r = await api("GET", "/api/shares?path=" + encodeURIComponent(path));
      const list = dlg.querySelector("#share-links");
      list.innerHTML = r.shares.length ? r.shares.map((s) => {
        const url = `${location.origin}/s/${s.token}`;
        return `<div class="share-link" data-token="${s.token}"><input readonly value="${esc(url)}"><button type="button" class="icon-btn" data-s="copy" title="${esc(t("action.copy"))}">${I("content_copy")}</button><button type="button" class="icon-btn" data-s="del" title="${esc(t("share.revoke"))}">${I("link_off")}</button>
          <div class="muted small">${esc(t("share.meta", { views: s.views, date: fmtFull(s.created) }))}${s.expires ? " · " + esc(t("share.until", { date: fmtFull(s.expires) })) : ""}</div></div>`;
      }).join("") : `<p class="muted">${esc(t("share.none"))}</p>`;
    };
    dlg.querySelector("#share-note-name").textContent = stem(path);
    dlg.querySelector("#share-create").onclick = async () => {
      try {
        const days = +dlg.querySelector("#share-days").value || null;
        const s = await api("POST", "/api/shares", { path, days });
        await draw();
        copy(`${location.origin}/s/${s.token}`);
      } catch (e) { fail(e); }
    };
    dlg.querySelector("#share-links").onclick = async (e) => {
      const b = e.target.closest("[data-s]"); if (!b) return;
      const row = b.closest("[data-token]");
      if (b.dataset.s === "copy") copy(row.querySelector("input").value);
      else { try { await api("DELETE", "/api/shares/" + row.dataset.token); await draw(); } catch (er) { fail(er); } }
    };
    try { await draw(); } catch (e) { return fail(e); }
    dlg.showModal();
  }

  function exportItems(path) {
    const dl = (fmt) => async () => {
      if (S.dirty) await ctx.save();
      const a = document.createElement("a");
      a.href = `/api/export?path=${encodeURIComponent(path)}&format=${fmt}`;
      a.download = "";
      document.body.append(a);
      a.click();
      a.remove();
    };
    return [
      { icon: "description", label: t("export.docx"), run: dl("docx") },
      { icon: "picture_as_pdf", label: t("export.pdf"), run: async () => { if (S.mode !== "preview") ctx.setMode("preview"); await new Promise((r) => setTimeout(r, 700)); window.print(); } },
      { icon: "html", label: t("export.html"), run: dl("html") },
      { icon: "markdown", label: t("export.md"), run: dl("md") },
    ];
  }

  // ------------------------------------------------------------------ live events
  let es = null, treeTimer = 0, noteTimer = 0;
  function connectEvents() {
    if (es || typeof EventSource === "undefined") return;
    es = new EventSource("/api/events");
    es.onmessage = (m) => {
      let ev;
      try { ev = JSON.parse(m.data); } catch { return; }
      if (ev.type === "hello") return;
      if (ev.type === "comments" || ev.type === "suggestions") {
        if (ev.path === S.path) loadNotes();
        return;
      }
      if (ev.type === "note" && ev.path === S.path && ev.hash && ev.hash === S.note?.hash) return; // our own save
      clearTimeout(treeTimer);
      treeTimer = setTimeout(() => poll(true), ev.path === S.path ? 50 : 400);
      if (ev.path === S.path) { clearTimeout(noteTimer); noteTimer = setTimeout(() => loadNotes(), 300); }
    };
    es.onerror = () => {
      // The browser retries on its own; after a logout it would keep failing.
      if (es.readyState === EventSource.CLOSED) { es = null; setTimeout(connectEvents, 15000); }
    };
  }
  function disconnectEvents() { es?.close(); es = null; }

  // ------------------------------------------------------------------ wiring
  $("#panel-body").addEventListener("click", panelClick);
  $("#panel-body").addEventListener("submit", panelSubmit);
  $("#panel-body").addEventListener("change", (e) => { if (e.target.id === "show-resolved") { D.showResolved = e.target.checked; renderComments($("#panel-body")); } });
  $("#panel-body").addEventListener("keydown", (e) => {
    if (S.tab !== "comments" || e.key !== "Enter" || !e.target.matches("textarea") || e.shiftKey) return;
    if (e.ctrlKey || e.metaKey || e.target.closest(".reply")) { e.preventDefault(); e.target.form.requestSubmit(); }
  });
  $("#panel-body").addEventListener("click", (e) => {
    if (S.tab !== "outline") return;
    const a = e.target.closest("[data-line]");
    if (a) { if (S.mode === "preview") ctx.setMode("edit"); ed.gotoLine(+a.dataset.line); }
  });
  $("#doc-head").addEventListener("click", headClick);
  ed.addEventListener("input", () => {
    clearTimeout(D.outlineTimer);
    D.outlineTimer = setTimeout(() => { if (panelOpen() && S.tab === "outline") renderOutline($("#panel-body")); }, 500);
  });

  return {
    onOpen, loadNotes, renderComments, renderOutline, renderHeader, newComment, newSuggestion, commentOnSelection,
    showComment, decideSuggestion, noteEmbed, chartData, showArtifact, shareDialog, exportItems, connectEvents, disconnectEvents,
    openCommentsTab,
  };
}
