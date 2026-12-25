import { $, esc, api, boot, toast, fail, icon } from "/crab-shell.js";
import { hydrate, setIconRenderer } from "/blocks.js";

setIconRenderer(icon);

let current = null;

async function loadNotes() {
  const { notes } = await api("GET", "/api/notes");
  $("#doc-list").innerHTML = (notes || [])
    .map(
      (n) =>
        `<li><div class="tree-row${n.path === current ? " on" : ""}" data-path="${esc(n.path)}"><i data-icon="description">${icon("description")}</i><span class="name">${esc(n.title || n.path)}</span></div></li>`
    )
    .join("");
  $("#doc-list").querySelectorAll("[data-path]").forEach((el) => {
    el.addEventListener("click", () => openDoc(el.dataset.path));
  });
  return notes || [];
}

async function openDoc(path) {
  current = path;
  document.querySelectorAll("#doc-list .tree-row").forEach((el) => el.classList.toggle("on", el.dataset.path === path));
  const [{ note, html }, { comments }, { suggestions }, { shares }] = await Promise.all([
    api("GET", `/api/note?path=${encodeURIComponent(path)}`),
    api("GET", `/api/comments?path=${encodeURIComponent(path)}&resolved=true`),
    api("GET", `/api/suggestions?path=${encodeURIComponent(path)}&pending=true`),
    api("GET", `/api/shares?path=${encodeURIComponent(path)}`),
  ]);
  $("#doc-title").textContent = note.title || path;
  $("#doc-body").innerHTML = html;
  hydrate($("#doc-body"));

  const side = $("#doc-side");
  side.innerHTML = `
    <div class="docs-card">
      <div class="docs-card-head"><strong>Öneriler (${suggestions.length})</strong></div>
      ${suggestions.length ? suggestions.map((s) => `
        <div class="docs-item">
          <div class="body-small"><del>${esc(s.old)}</del> → <strong>${esc(s.new)}</strong></div>
          ${s.reason ? `<div class="muted body-small">${esc(s.reason)}</div>` : ""}
          <div style="display:flex;gap:6px;margin-top:6px;">
            <button class="btn filled" data-acc="${s.id}">Kabul</button>
            <button class="btn text" data-rej="${s.id}">Red</button>
          </div>
        </div>
      `).join("") : `<div class="muted body-small">Bekleyen öneri yok.</div>`}
    </div>
    <div class="docs-card">
      <div class="docs-card-head"><strong>Yorumlar (${comments.length})</strong><button class="btn text" id="add-comment">+ Yorum</button></div>
      ${comments.length ? comments.map((c) => `
        <div class="docs-item">
          <div class="body-small"><strong>${esc(c.author)}</strong>${c.resolved ? " · Çözüldü" : ""}</div>
          ${c.quote ? `<div class="muted body-small">“${esc(c.quote)}”</div>` : ""}
          <div>${esc(c.body)}</div>
          <button class="btn text" data-res="${c.id}" data-to="${!c.resolved}">${c.resolved ? "Yeniden aç" : "Çöz"}</button>
        </div>
      `).join("") : `<div class="muted body-small">Yorum yok.</div>`}
    </div>
    <div class="docs-card">
      <div class="docs-card-head"><strong>Paylaşım linkleri (${shares.length})</strong></div>
      ${shares.length ? shares.map((sh) => `
        <div class="docs-item">
          <a href="/s/${esc(sh.token)}" target="_blank">/s/${esc(sh.token.slice(0, 10))}…</a>
          <button class="btn text" data-unshare="${esc(sh.token)}">İptal</button>
        </div>
      `).join("") : `<div class="muted body-small">Aktif paylaşım yok.</div>`}
    </div>
  `;
  side.querySelectorAll("[data-acc]").forEach((b) => b.addEventListener("click", async () => {
    await api("POST", `/api/suggestions/${b.dataset.acc}/accept`);
    toast("Öneri uygulandı"); openDoc(path);
  }));
  side.querySelectorAll("[data-rej]").forEach((b) => b.addEventListener("click", async () => {
    await api("POST", `/api/suggestions/${b.dataset.rej}/reject`);
    openDoc(path);
  }));
  side.querySelectorAll("[data-res]").forEach((b) => b.addEventListener("click", async () => {
    await api("POST", `/api/comments/${b.dataset.res}/resolve`, { resolved: b.dataset.to === "true" });
    openDoc(path);
  }));
  side.querySelectorAll("[data-unshare]").forEach((b) => b.addEventListener("click", async () => {
    await api("DELETE", `/api/shares/${encodeURIComponent(b.dataset.unshare)}`);
    openDoc(path);
  }));
  $("#add-comment")?.addEventListener("click", async () => {
    const body = prompt("Yorum:");
    if (!body?.trim()) return;
    await api("POST", "/api/comments", { path, body: body.trim() });
    openDoc(path);
  });
}

boot({
  appName: "docscrab",
  hue: 35,
  onReady: async () => {
    $("#doc-body").addEventListener("click", (e) => {
      const a = e.target.closest("a.wikilink");
      if (!a) return;
      e.preventDefault(); // "#/n/…" is an address of the full app
      if (a.dataset.note) openDoc(a.dataset.note);
    });
    $("#btn-share").addEventListener("click", async () => {
      if (!current) return;
      const share = await api("POST", "/api/shares", { path: current });
      toast(`Paylaşım: /s/${share.token}`);
      openDoc(current);
    });
    $("#btn-export-html").addEventListener("click", () => {
      if (current) location.href = `/api/export?path=${encodeURIComponent(current)}&format=html`;
    });
    $("#btn-export-docx").addEventListener("click", () => {
      if (current) location.href = `/api/export?path=${encodeURIComponent(current)}&format=docx`;
    });
    const list = await loadNotes();
    if (list.length) openDoc(list[0].path);
  },
});
