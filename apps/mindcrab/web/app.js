import { $, esc, api, boot, toast, icon, hydrateIcons } from "/crab-shell.js";

let notes = [];
let current = null; // { path, title, content, hash }
let mode = "split";
let saveTimer = null;

function showView(name) {
  $("#note-view").hidden = name !== "note";
  $("#graph-view").hidden = name !== "graph";
  $("#list-view").hidden = name !== "list";
}

function setMode(m) {
  mode = m;
  const nv = $("#note-view");
  nv.classList.remove("mode-edit", "mode-split", "mode-preview");
  nv.classList.add(`mode-${m}`);
  document.querySelectorAll("#mode-switch button").forEach((b) => b.classList.toggle("on", b.dataset.mode === m));
}

async function loadTree() {
  const [treeRes, tagsRes] = await Promise.all([api("GET", "/api/tree"), api("GET", "/api/tags")]);
  notes = treeRes.notes || [];
  const tree = $("#tree");
  tree.innerHTML = notes.length
    ? notes
        .map(
          (n) =>
            `<li><div class="tree-row${current?.path === n.path ? " on" : ""}" data-path="${esc(n.path)}">${icon("description")}<span class="name">${esc(n.title || n.path)}</span></div></li>`
        )
        .join("")
    : `<li class="muted body-small" style="padding:12px;">Henüz not yok.</li>`;
  tree.querySelectorAll("[data-path]").forEach((el) => el.addEventListener("click", () => openNote(el.dataset.path)));

  $("#tag-list").innerHTML = (tagsRes.tags || [])
    .slice(0, 40)
    .map((x) => `<button class="chip" data-tag="${esc(x.tag)}">#${esc(x.tag)} <span class="muted">${x.count}</span></button>`)
    .join("");
  $("#tag-list").querySelectorAll("[data-tag]").forEach((el) => el.addEventListener("click", () => runSearch(`tag:${el.dataset.tag}`)));
}

async function renderPreview() {
  if (!current || mode === "edit") return;
  const r = await api("POST", "/api/render", { path: current.path, content: $("#editor").value });
  $("#preview").innerHTML = r.html;
  $("#preview").querySelectorAll("a[data-wikilink]").forEach((a) => {
    a.addEventListener("click", async (e) => {
      e.preventDefault();
      const target = a.dataset.wikilink;
      const res = await api("GET", `/api/resolve?path=${encodeURIComponent(target)}`);
      if (res.path) openNote(res.path);
      else toast(`Not bulunamadı: ${target}`);
    });
  });
}

async function openNote(path) {
  showView("note");
  const n = await api("GET", `/api/note?path=${encodeURIComponent(path)}`);
  current = n;
  location.hash = "#" + encodeURIComponent(path);
  $("#note-title").textContent = n.title || path;
  $("#crumbs").textContent = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
  $("#editor").value = n.content;
  $("#save-state").textContent = "";
  document.querySelectorAll("#tree .tree-row").forEach((el) => el.classList.toggle("on", el.dataset.path === path));
  await renderPreview();
}

async function saveNow() {
  if (!current) return;
  const content = $("#editor").value;
  if (content === current.content) return;
  $("#save-state").textContent = "Kaydediliyor…";
  try {
    const r = await api("PUT", "/api/note", { path: current.path, content, expected_hash: current.hash });
    current.content = content;
    current.hash = r.hash;
    $("#save-state").textContent = "Kaydedildi";
    await renderPreview();
  } catch (e) {
    $("#save-state").textContent = "Çakışma / Hata";
    toast(e.message || "Kaydedilemedi");
  }
}

async function runSearch(q) {
  showView("list");
  const res = await api("GET", `/api/search?q=${encodeURIComponent(q)}&limit=40`);
  const list = $("#list-view");
  list.innerHTML = `<h2>Arama: ${esc(q)}</h2>` +
    ((res.hits || []).length
      ? res.hits.map((h) => `<div class="mc-card" data-open="${esc(h.path)}"><strong>${esc(h.title || h.path)}</strong><div class="muted body-small">${esc(h.path)}</div></div>`).join("")
      : `<p class="muted">Sonuç bulunamadı.</p>`);
  list.querySelectorAll("[data-open]").forEach((el) => el.addEventListener("click", () => openNote(el.dataset.open)));
}

async function showLinks() {
  if (!current) return;
  const panel = $("#side-panel");
  const r = await api("GET", `/api/links?path=${encodeURIComponent(current.path)}`);
  panel.hidden = false;
  panel.innerHTML = `
    <div class="mc-side-head"><strong>Bağlantılar</strong><button class="icon-btn" id="close-side">${icon("close")}</button></div>
    <div class="label-large">Geri bağlantılar (${r.backlinks.length})</div>
    ${r.backlinks.map((b) => `<div class="mc-card" data-open="${esc(b.path)}"><strong>${esc(b.title)}</strong><div class="muted body-small">${esc(b.context)}</div></div>`).join("") || `<div class="muted body-small">Yok</div>`}
    <div class="label-large" style="margin-top:12px;">Giden (${r.outgoing.length})</div>
    ${r.outgoing.map((o) => `<div class="mc-card"${o.path ? ` data-open="${esc(o.path)}"` : ""}>${esc(o.target)}</div>`).join("") || `<div class="muted body-small">Yok</div>`}
  `;
  panel.querySelector("#close-side").addEventListener("click", () => (panel.hidden = true));
  panel.querySelectorAll("[data-open]").forEach((el) => el.addEventListener("click", () => openNote(el.dataset.open)));
}

async function showHistory() {
  if (!current) return;
  const panel = $("#side-panel");
  const r = await api("GET", `/api/history?path=${encodeURIComponent(current.path)}`);
  panel.hidden = false;
  panel.innerHTML = `
    <div class="mc-side-head"><strong>Geçmiş</strong><button class="icon-btn" id="close-side">${icon("close")}</button></div>
    ${(r.revisions || []).map((v) => `
      <div class="mc-card">
        <div class="body-small"><strong>${esc(v.source)}</strong> · ${new Date(v.created_at).toLocaleString()}</div>
        <button class="btn text" data-restore="${v.id}">Geri yükle</button>
      </div>`).join("") || `<div class="muted body-small">Kayıtlı sürüm yok.</div>`}
  `;
  panel.querySelector("#close-side").addEventListener("click", () => (panel.hidden = true));
  panel.querySelectorAll("[data-restore]").forEach((b) => b.addEventListener("click", async () => {
    await api("POST", "/api/restore", { id: Number(b.dataset.restore) });
    toast("Sürüm geri yüklendi");
    await openNote(current.path);
  }));
}

async function showGraph() {
  showView("graph");
  const data = await api("GET", "/api/graph");
  const canvas = $("#graph-canvas");
  const ctx = canvas.getContext("2d");
  const w = canvas.width = canvas.parentElement.clientWidth || 800;
  const h = canvas.height = canvas.parentElement.clientHeight || 600;
  ctx.clearRect(0, 0, w, h);
  const pos = new Map();
  const n = data.nodes.length || 1;
  data.nodes.forEach((node, i) => {
    const a = (i / n) * Math.PI * 2;
    const r = Math.min(w, h) * 0.34;
    pos.set(node.id, [w / 2 + Math.cos(a) * r, h / 2 + Math.sin(a) * r]);
  });
  ctx.strokeStyle = "rgba(128,128,140,.4)";
  for (const [s, t] of data.edges) {
    const a = pos.get(s), b = pos.get(t);
    if (!a || !b) continue;
    ctx.beginPath(); ctx.moveTo(a[0], a[1]); ctx.lineTo(b[0], b[1]); ctx.stroke();
  }
  ctx.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--primary").trim() || "#6b4fa0";
  ctx.font = "12px sans-serif";
  for (const node of data.nodes) {
    const [x, y] = pos.get(node.id);
    ctx.beginPath(); ctx.arc(x, y, 5, 0, Math.PI * 2); ctx.fill();
    ctx.fillText(node.title || node.id, x + 8, y + 4);
  }
}

boot({
  appName: "mindcrab",
  hue: 285,
  onReady: async () => {
    hydrateIcons();
    await loadTree();
    document.querySelectorAll("#mode-switch button").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode)));
    $("#editor").addEventListener("input", () => {
      $("#save-state").textContent = "Düzenlendi";
      clearTimeout(saveTimer);
      saveTimer = setTimeout(saveNow, 700);
    });
    $("#new-note").addEventListener("click", async () => {
      const name = prompt("Yeni not adı:", "Yeni Not");
      if (!name?.trim()) return;
      const p = name.trim().endsWith(".md") ? name.trim() : `${name.trim()}.md`;
      await api("POST", "/api/note", { path: p, content: `# ${name.trim().replace(/\.md$/i, "")}\n\n` });
      await loadTree();
      await openNote(p);
    });
    $("#new-folder").addEventListener("click", async () => {
      const name = prompt("Klasör adı:");
      if (!name?.trim()) return;
      await api("POST", "/api/folder", { path: name.trim() });
      toast("Klasör oluşturuldu");
      await loadTree();
    });
    $("#search-form").addEventListener("submit", (e) => {
      e.preventDefault();
      const q = $("#search-input").value.trim();
      if (q) runSearch(q);
    });
    $("#open-graph").addEventListener("click", showGraph);
    $("#btn-links").addEventListener("click", showLinks);
    $("#btn-history").addEventListener("click", showHistory);
    $("#btn-delete").addEventListener("click", async () => {
      if (!current || !confirm(`Silinsin mi? (${current.path})`)) return;
      await api("DELETE", `/api/note?path=${encodeURIComponent(current.path)}`);
      current = null;
      await loadTree();
      if (notes.length) openNote(notes[0].path);
    });
    const init = decodeURIComponent(location.hash.slice(1));
    if (init && notes.some((n) => n.path === init)) await openNote(init);
    else if (notes.length) await openNote(notes[0].path);
  },
});
