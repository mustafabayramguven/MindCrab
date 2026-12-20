import { $, esc, api, boot, toast, icon, hydrateIcons } from "/crab-shell.js";
import { t, LANG } from "/i18n.js";
import { createCalendar } from "/calendar.js";

let dailyDir = "Journal";
let notes = [];
let showDone = false;

const cal = createCalendar({
  api,
  t,
  I: icon,
  esc,
  LANG,
  toast,
  hydrate: hydrateIcons,
  get dailyDir() { return dailyDir; },
  openNote: (p) => showJournal(p),
  openPeriod: async (period, date) => {
    const r = await api("POST", "/api/daily", { period, date });
    showJournal(r.path);
  },
  refreshTasksBadge: () => {},
});

function setActive(tab) {
  document.querySelectorAll(".nav-item[data-tab]").forEach((el) => el.classList.toggle("on", el.dataset.tab === tab));
}

async function showCalendar() {
  setActive("calendar");
  $("#page-title").textContent = "Takvim";
  const page = $("#page-view");
  await cal.render(page);
  hydrateIcons(page);
}

async function showTasks() {
  setActive("tasks");
  $("#page-title").textContent = "Görevler";
  const page = $("#page-view");
  const { tasks } = await api("GET", `/api/tasks?done=${showDone ? "true" : "false"}`);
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
            <button class="icon-btn" data-del="${esc(x.path)}" data-line="${x.line}" data-raw="${esc(x.raw)}">${icon("delete")}</button>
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
  setActive("journal");
  if (!path) {
    const r = await api("POST", "/api/daily", { period: "day" });
    path = r.path;
  }
  const n = await api("GET", "/api/note?path=" + encodeURIComponent(path));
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
  if (h.startsWith("#/tasks")) await showTasks();
  else if (h.startsWith("#/journal")) await showJournal();
  else await showCalendar();
}

boot({
  appName: "daycrab",
  hue: 155,
  onReady: async (session) => {
    dailyDir = session.settings?.daily_dir || "Journal";
    notes = (await api("GET", "/api/tree")).notes || [];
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
