import { $, esc, encPath, api, boot, toast, icon, hydrateIcons } from "/crab-shell.js";
import { t } from "/i18n.js";
import { CanvasEditor } from "/canvas.js";

let editor = null;
let current = null;
let notes = [];

async function loadList() {
  const [cRes, nRes] = await Promise.all([api("GET", "/api/canvases"), api("GET", "/api/notes")]);
  notes = nRes.notes || [];
  const list = cRes.canvases || [];
  $("#canvas-list").innerHTML = list.length
    ? list
        .map(
          (p) =>
            `<li><div class="tree-row${p === current ? " on" : ""}" data-path="${esc(p)}">${icon("dashboard")}<span class="name">${esc(p.replace(/\.canvas$/i, ""))}</span></div></li>`
        )
        .join("")
    : `<li class="muted body-small" style="padding:12px">Henüz .canvas dosyası yok.</li>`;
  $("#canvas-list").querySelectorAll("[data-path]").forEach((el) => {
    el.addEventListener("click", () => openCanvas(el.dataset.path));
  });
  return list;
}

function openCanvas(path) {
  if (editor) {
    editor.destroy();
    editor = null;
  }
  current = path;
  location.hash = "#" + encPath(path);
  $("#canvas-title").textContent = path.split("/").pop().replace(/\.canvas$/i, "");
  document.querySelectorAll("#canvas-list .tree-row").forEach((el) => el.classList.toggle("on", el.dataset.path === path));
  const root = $("#canvas-view");
  root.innerHTML = "";
  editor = new CanvasEditor(root, path, {
    api,
    t,
    I: icon,
    toast,
    esc,
    hydrate: hydrateIcons,
    openNote: (p) => toast("Not: " + p),
    pickNote: async () => prompt("Not yolu:", notes[0]?.path || ""),
    noteTitle: (p) => notes.find((n) => n.path === p)?.title || p.split("/").pop().replace(/\.md$/i, ""),
    resolveName: (name) => notes.find((n) => n.path === name || n.path.endsWith("/" + name))?.path || name,
    encPath,
  });
  editor.load();
}

boot({
  appName: "canvascrab",
  hue: 210,
  onReady: async () => {
    $("#new-canvas").addEventListener("click", async () => {
      const name = prompt("Yeni tuval adı:", "Tuval");
      if (!name || !name.trim()) return;
      const r = await api("PUT", "/api/canvas", { path: name.trim(), content: { nodes: [], edges: [] } });
      await loadList();
      openCanvas(r.path);
    });
    const list = await loadList();
    const initial = decodeURIComponent(location.hash.slice(1));
    if (initial && list.includes(initial)) openCanvas(initial);
    else if (list.length) openCanvas(list[0]);
  },
});
