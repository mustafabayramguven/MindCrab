import { $, $$, esc, encPath, api, boot, toast, fail, dialogPrompt, icon, hydrateIcons } from "/crab-shell.js";
import { t, LANG } from "/i18n.js";
import { createCalendar } from "/calendar.js";

let showDone = false;

// What the full app's shell gives the calendar.
const S = { notes: [], settings: null, page: null, calDate: null };
const stem = (p) => p.split("/").pop().replace(/\.md$/i, "");
const store = {
  get(k, d) { try { return JSON.parse(localStorage.getItem("mc." + k)) ?? d; } catch { return d; } },
  set(k, v) { try { localStorage.setItem("mc." + k, JSON.stringify(v)); } catch {} },
};
const loadTree = async () => { S.notes = (await api("GET", "/api/tree")).notes || []; };
const onPage = (name) => S.page === name;
let seq = 0;
function beginPage(name, title) {
  const page = $("#page-view");
  if (!onPage(name)) {
    page.innerHTML = "";
    page.onclick = page.onchange = page.onpointerdown = null; // the calendar's
  }
  S.page = name;
  $("#page-title").textContent = title;
  $$(".nav-item[data-tab]").forEach((el) => el.classList.toggle("on", el.dataset.tab === name));
  const mine = ++seq;
  return () => mine === seq;
}

const { showCalendar } = createCalendar({
  $, $$, esc, encPath, api, t, LANG, toast, fail, dialogPrompt, stem, store, S, loadTree, onPage, beginPage,
  I: (name) => `<i data-icon="${name}">${icon(name)}</i>`,
  page: () => $("#page-view"),
  dailyDir: () => S.settings?.daily_dir || "Journal",
  linkText: (s) => s.replace(/\[\[([^\]|#]+)(?:#[^\]|]*)?(?:\|([^\]]+))?\]\]/g, (_, a, b) => b || a),
  openPeriod: async (period, date) => {
    try { showJournal((await api("POST", "/api/daily", { period, date })).path); } catch (e) { fail(e); }
  },
  refreshTaskBadge: () => {},
});

async function showTasks() {
  const live = beginPage("tasks", "Görevler");
  const page = $("#page-view");
  const { tasks } = await api("GET", `/api/tasks${showDone ? "?done=1" : ""}`);
  if (!live()) return;
  page.innerHTML = `
    <div class="day-wrap">
      <div class="day-head">
        <label class="switch-row"><input type="checkbox" id="toggle-done" ${showDone ? "checked" : ""}><span class="switch"></span><span>Tamamlananları göster</span></label>
      </div>
      <div class="day-list">
        ${tasks.length ? tasks.map((x) => `
          <div class="day-task${x.done ? " done" : ""}">
            <input type="checkbox" ${x.done ? "checked" : ""} data-path="${esc(x.path)}" data-line="${x.line}" data-raw="${esc(x.raw)}">
            <div class="day-task-body">
              <div>${esc(x.text)}</div>
              <div class="muted body-small">${esc(x.title)}${x.date ? " · " + esc(x.date) : ""}${x.time ? " " + esc(x.time) : ""}</div>
            </div>
            <button class="icon-btn" data-del="${esc(x.path)}" data-line="${x.line}" data-raw="${esc(x.raw)}"><i data-icon="delete">${icon("delete")}</i></button>
          </div>
        `).join("") : `<p class="muted">Görev bulunamadı.</p>`}
      </div>
    </div>`;
  $("#toggle-done").addEventListener("change", (e) => { showDone = e.target.checked; showTasks(); });
  page.querySelectorAll('input[type="checkbox"][data-path]').forEach((cb) => {
    cb.addEventListener("change", async () => {
      await api("POST", "/api/tasks/toggle", { path: cb.dataset.path, line: Number(cb.dataset.line), raw: cb.dataset.raw });
      showTasks();
    });
  });
  page.querySelectorAll("button[data-del]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      await api("POST", "/api/tasks/delete", { path: btn.dataset.del, line: Number(btn.dataset.line), raw: btn.dataset.raw });
      showTasks();
    });
  });
}

async function showJournal(path) {
  const live = beginPage("journal", "Bugünün Notu");
  if (!path) {
    const r = await api("POST", "/api/daily", { period: "day" });
    path = r.path;
  }
  const n = await api("GET", "/api/note?path=" + encodeURIComponent(path));
  if (!live()) return;
  $("#page-title").textContent = n.title || path;
  const page = $("#page-view");
  page.innerHTML = `
    <div class="day-wrap">
      <textarea id="journal-editor" class="day-editor">${esc(n.content)}</textarea>
      <div style="display:flex;justify-content:flex-end;margin-top:10px;">
        <button class="btn filled" id="journal-save">Kaydet</button>
      </div>
    </div>`;
  $("#journal-save").addEventListener("click", async () => {
    const r = await api("PUT", "/api/note", { path, content: $("#journal-editor").value, expected_hash: n.hash });
    n.hash = r.hash;
    toast("Kaydedildi");
  });
}

async function route() {
  const h = location.hash || "#/calendar";
  try {
    if (h.startsWith("#/tasks")) await showTasks();
    else if (h.startsWith("#/journal")) await showJournal();
    else if (h.startsWith("#/n/")) await showJournal(decodeURIComponent(h.slice(4))); // "in <note>" of an event
    else await showCalendar();
  } catch (e) { fail(e); }
}

boot({
  appName: "daycrab",
  hue: 155,
  onReady: async (session) => {
    S.settings = session.settings;
    await loadTree();
    $("#quick-task").addEventListener("click", async () => {
      const text = prompt("Görev:");
      if (!text || !text.trim()) return;
      const due = prompt("Tarih (YYYY-MM-DD, boş = bugün):", new Date().toISOString().slice(0, 10));
      await api("POST", "/api/tasks", { text: text.trim(), due: due?.trim() || null });
      toast("Görev eklendi");
      route();
    });
    window.addEventListener("hashchange", route);
    await route();
  },
});
