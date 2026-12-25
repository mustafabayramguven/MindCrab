import { $, esc, encPath, api, boot, toast, fail, decode, dialogPrompt, icon, hydrateIcons } from "/crab-shell.js";
import { t } from "/i18n.js";
import { CanvasEditor } from "/canvas.js";

let editor = null;
let current = null;
let mindcrab = null; // address of the full app, which can open notes

async function loadList() {
  const list = (await api("GET", "/api/canvases")).canvases || [];
  $("#canvas-list").innerHTML = list.length
    ? list
        .map(
          (p) =>
            `<li><div class="tree-row${p === current ? " on" : ""}" data-path="${esc(p)}"><i data-icon="dashboard">${icon("dashboard")}</i><span class="name">${esc(p.replace(/\.canvas$/i, ""))}</span></div></li>`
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
    esc,
    fail,
    dialogPrompt,
    enhance: hydrateIcons,
    go: (p) => (mindcrab ? open(mindcrab.replace(/\/$/, "") + "/#/n/" + encPath(p), "_blank", "noopener") : toast(p)),
  });
  editor.load().catch(fail);
}

boot({
  appName: "canvascrab",
  hue: 210,
  onReady: async (session) => {
    mindcrab = session.apps?.mindcrab || null;
    $("#new-canvas").addEventListener("click", async () => {
      const name = prompt("Yeni tuval adı:", "Tuval");
      if (!name || !name.trim()) return;
      try {
        const r = await api("PUT", "/api/canvas", { path: name.trim(), content: { nodes: [], edges: [] }, expected_hash: "new" });
        await loadList();
        openCanvas(r.path);
      } catch (e) {
        fail(e.status === 409 ? new Error("Bu adda bir tuval zaten var.") : e);
      }
    });
    const list = await loadList();
    const initial = decode(location.hash.slice(1));
    if (initial && list.includes(initial)) openCanvas(initial);
    else if (list.length) openCanvas(list[0]);
  },
});
