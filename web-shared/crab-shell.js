// Shared lightweight client shell for MindCrab sub-applications.
import { ICONS } from "/icons.js";

export const $ = (s, r = document) => r.querySelector(s);
export const $$ = (s, r = document) => [...r.querySelectorAll(s)];
export const esc = (s) =>
  String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
export const encPath = (p) => p.split("/").map(encodeURIComponent).join("/");

export function icon(name) {
  const d = ICONS[name];
  return d ? `<svg viewBox="0 -960 960 960" aria-hidden="true"><path d="${d}"/></svg>` : "";
}

export function hydrateIcons(root = document) {
  root.querySelectorAll("i[data-icon]").forEach((el) => {
    if (!el.firstChild) el.innerHTML = icon(el.dataset.icon);
  });
}

export function applyTheme(hue = 285) {
  document.documentElement.style.setProperty("--h", String(hue));
  const dark =
    localStorage.getItem("mc.theme") === "dark" ||
    (localStorage.getItem("mc.theme") !== "light" &&
      matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
}

export class ApiError extends Error {
  constructor(status, msg) {
    super(msg);
    this.status = status;
  }
}

export async function api(method, url, body) {
  const init = { method, headers: {}, credentials: "same-origin" };
  if (body !== undefined) {
    init.headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  const r = await fetch(url, init);
  if (r.status === 401) {
    throw new ApiError(401, "login required");
  }
  if (!r.ok) {
    let msg = r.statusText;
    try {
      const j = await r.json();
      if (j.error) msg = j.error;
    } catch {}
    throw new ApiError(r.status, msg);
  }
  const ct = r.headers.get("content-type") || "";
  return ct.includes("application/json") ? r.json() : r.text();
}

export function toast(msg, ms = 2600) {
  let el = $("#crab-toast");
  if (!el) {
    el = document.createElement("div");
    el.id = "crab-toast";
    el.style.cssText =
      "position:fixed;left:50%;bottom:20px;transform:translateX(-50%);padding:10px 18px;border-radius:12px;" +
      "background:var(--inverse-surface);color:var(--inverse-on-surface);font-size:14px;z-index:999;" +
      "box-shadow:var(--shadow-3);transition:opacity .2s;";
    document.body.appendChild(el);
  }
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(el._t);
  el._t = setTimeout(() => (el.hidden = true), ms);
}

export const fail = (e) => toast(e?.message || "Error", 5000);
export const decode = (s) => { try { return decodeURIComponent(s); } catch { return s; } };

/** The full app's dialogPrompt, on the browser's own dialogs. */
export async function dialogPrompt({ title, text = "", label = "", value = "", input = true }) {
  const q = [title, text, label].filter(Boolean).join("\n");
  return input ? prompt(q, value)?.trim() || null : confirm(q) || null;
}

// A failed request nobody handled is still shown.
addEventListener("unhandledrejection", (e) => fail(e.reason));

const APP_META = {
  mindcrab: { label: "MindCrab", icon: "edit_note" },
  intcrab: { label: "IntCrab", icon: "smart_toy" },
  daycrab: { label: "DayCrab", icon: "calendar_month" },
  canvascrab: { label: "CanvasCrab", icon: "dashboard" },
  docscrab: { label: "DocsCrab", icon: "description" },
};

const webUrl = (u) => { try { return /^https?:$/.test(new URL(u, location.href).protocol); } catch { return false; } };

export function renderSwitcher(container, apps = {}, current = "") {
  if (!container) return;
  const entries = Object.entries(apps).filter(([, url]) => url && webUrl(url));
  if (!entries.length) {
    container.hidden = true;
    return;
  }
  container.hidden = false;
  container.innerHTML = entries
    .map(([key, url]) => {
      const m = APP_META[key] || { label: key, icon: "apps" };
      const on = key === current ? " on" : "";
      return `<a class="crab-switch-link${on}" href="${esc(url)}" target="_self">${icon(m.icon)}<span>${esc(m.label)}</span></a>`;
    })
    .join("");
}

export async function boot({ appName, hue = 285, onReady }) {
  applyTheme(hue);
  hydrateIcons();
  const loginSec = $("#login");
  const appSec = $("#app");
  const showLogin = () => {
    if (appSec) appSec.hidden = true;
    if (loginSec) loginSec.hidden = false;
  };
  const start = async () => {
    try {
      const session = await api("GET", "/api/session");
      if (loginSec) loginSec.hidden = true;
      if (appSec) appSec.hidden = false;
      renderSwitcher($("#app-switcher"), session.apps || {}, appName);
      await onReady(session);
    } catch (e) {
      if (e.status === 401) showLogin();
      else toast(e.message || "Error");
    }
  };
  const form = $("#login-form");
  if (form) {
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const err = $("#login-error");
      if (err) err.hidden = true;
      try {
        await api("POST", "/api/login", { token: $("#login-token").value.trim() });
        await start();
      } catch (ex) {
        if (err) {
          err.textContent = ex.message || "Login failed";
          err.hidden = false;
        }
      }
    });
  }
  const logoutBtn = $("#logout-btn");
  if (logoutBtn) {
    logoutBtn.addEventListener("click", async () => {
      await api("POST", "/api/logout").catch(() => {});
      showLogin();
    });
  }
  await start();
}
