// Calendar: day / week / month / schedule views over checkbox tasks. The line format
// (times, subtasks, where new tasks go) is shared with the server and Android:
// docs/calendar-tasks.md.

export function createCalendar(h) {
  const { $, esc, api, t, toast, fail, I, S, encPath, stem, store, LANG, loadTree, beginPage, onPage, page, openPeriod, refreshTaskBadge, linkText, dailyDir } = h;
  const HOUR = 48; // px per hour in the time grid
  const SNAP = 15; // minutes
  const DAY_MIN = 24 * 60;
  const VIEWS = ["day", "week", "month", "agenda"];
  const VIEW_KEYS = { d: "day", w: "week", m: "month", a: "agenda" };
  const HUES = [250, 150, 300, 60, 190, 350, 25, 95];
  const PRIOS = [[0, "cal.p.none"], [-1, "cal.p.low"], [1, "cal.p.medium"], [2, "cal.p.high"], [3, "cal.p.highest"]];

  const pad = (n) => String(n).padStart(2, "0");
  const iso = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const parseIso = (s) => { const [y, m, d] = s.split("-").map(Number); return new Date(y, m - 1, d); };
  const addDays = (d, n) => { const x = new Date(d); x.setDate(x.getDate() + n); return x; };
  const todayIso = () => iso(new Date());
  const narrow = () => matchMedia("(max-width: 840px)").matches;
  const toMin = (hm) => (hm ? +hm.slice(0, 2) * 60 + +hm.slice(3, 5) : null);
  const fromMin = (m) => { m = Math.max(0, Math.min(DAY_MIN - 1, Math.round(m))); return `${pad(Math.floor(m / 60))}:${pad(m % 60)}`; };
  const snap = (m) => Math.round(m / SNAP) * SNAP;
  const nowMin = () => { const n = new Date(); return n.getHours() * 60 + n.getMinutes(); };
  const fmt = (o) => new Intl.DateTimeFormat(LANG, o);
  const hourLabel = (i) => new Date(2000, 0, 1, i).toLocaleTimeString(LANG, { hour: "numeric", minute: "2-digit" });

  function isoWeek(d) {
    const x = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
    const day = x.getUTCDay() || 7;
    x.setUTCDate(x.getUTCDate() + 4 - day);
    const y0 = new Date(Date.UTC(x.getUTCFullYear(), 0, 1));
    return [x.getUTCFullYear(), Math.ceil(((x - y0) / 86400000 + 1) / 7)];
  }

  const view = () => { const v = store.get("calView", null); return VIEWS.includes(v) ? v : narrow() ? "day" : "month"; };
  const setView = (v) => { store.set("calView", v); showCalendar(); };
  const anchor = () => (S.calDate ? parseIso(S.calDate) : new Date());
  const setAnchor = (d) => { S.calDate = iso(d); showCalendar(); };

  function range(v, a) {
    if (v === "day") return [a, a];
    if (v === "week") { const s = addDays(a, -((a.getDay() + 6) % 7)); return [s, addDays(s, 6)]; }
    if (v === "agenda") return [a, addDays(a, 29)];
    const first = new Date(a.getFullYear(), a.getMonth(), 1);
    const s = addDays(first, -((first.getDay() + 6) % 7));
    return [s, addDays(s, 41)];
  }

  function step(dir) {
    const v = view(), a = anchor();
    if (v === "month") setAnchor(new Date(a.getFullYear(), a.getMonth() + dir, 1));
    else setAnchor(addDays(a, dir * (v === "week" ? 7 : v === "agenda" ? 30 : 1)));
  }

  // ------------------------------------------------------------ data
  let M = model([]);
  const keyOf = (x) => `${x.path}:${x.line}`;
  function model(tasks) {
    const byKey = new Map(), kids = new Map(), byDay = {};
    for (const x of tasks) { x.key = keyOf(x); byKey.set(x.key, x); }
    for (const x of tasks) {
      if (x.parent == null) continue;
      const pk = `${x.path}:${x.parent}`;
      if (byKey.has(pk)) { if (!kids.has(pk)) kids.set(pk, []); kids.get(pk).push(x); }
    }
    // On the calendar: top-level items, and subtasks with a date of their own.
    for (const x of tasks) {
      if (!x.date) continue;
      if (x.parent != null && !x.due && !x.scheduled && byKey.has(`${x.path}:${x.parent}`)) continue;
      (byDay[x.date] ||= []).push(x);
    }
    for (const l of Object.values(byDay)) l.sort(cmp);
    return { tasks, byKey, kids, byDay };
  }
  const cmp = (a, b) => (a.time || "").localeCompare(b.time || "") || a.done - b.done || b.priority - a.priority || a.text.localeCompare(b.text);
  const progress = (x) => { const k = M.kids.get(x.key); return k?.length ? [k.filter((c) => c.done).length, k.length] : null; };
  function late(x) {
    if (x.done || !x.date) return false;
    const today = todayIso();
    if (x.date < today) return true;
    if (x.date > today || !x.time) return false;
    return (x.end ? toMin(x.end) : toMin(x.time) + 60) < nowMin();
  }
  function hue(x) {
    if (x.path.startsWith(dailyDir() + "/")) return "var(--h)";
    let n = 7;
    for (const c of x.path) n = (n * 31 + c.charCodeAt(0)) >>> 0;
    return HUES[n % HUES.length];
  }
  const cls = (x) => (x.done ? " done" : "") + (late(x) ? " late" : "") + (x.priority >= 2 ? " hi" : "");
  const label = (x) => linkText(x.text) || "…";
  const timeText = (x) => (x.time ? x.time + (x.end ? ` – ${x.end}` : "") : t("cal.allDay"));
  const tip = (x) => `${timeText(x)} · ${label(x)} · ${stem(x.path)}`;
  const prog = (x) => { const p = progress(x); return p ? `<span class="pr">${p[0]}/${p[1]}</span>` : ""; };

  // ------------------------------------------------------------ rendering
  function chip(x) {
    return `<div class="ev-chip${cls(x)}${x.time ? " timed" : ""}" data-key="${esc(x.key)}" tabindex="0" style="--ch:${hue(x)}" title="${esc(tip(x))}">
      ${x.time ? `<b>${esc(x.time)}</b>` : ""}<span class="tx">${esc(label(x))}</span>${prog(x)}</div>`;
  }

  // Overlapping events share their column side by side.
  function layout(evs) {
    evs.sort((a, b) => a.s - b.s || b.e - a.e);
    let cluster = [], cols = [], end = -1;
    const flush = () => { for (const it of cluster) it.n = cols.length; cluster = []; cols = []; };
    for (const it of evs) {
      if (it.s >= end) { flush(); end = -1; }
      let c = cols.findIndex((e) => e <= it.s);
      if (c < 0) { c = cols.length; cols.push(it.e); } else cols[c] = it.e;
      it.col = c;
      cluster.push(it);
      end = Math.max(end, it.e);
    }
    flush();
    return evs;
  }
  const span = (x) => {
    const s = toMin(x.time);
    let e = x.end ? toMin(x.end) : s + 60;
    if (e <= s) e = DAY_MIN; // ends after midnight: draw to the end of the day
    return { s, e: Math.min(e, DAY_MIN) };
  };

  function block(it) {
    const { x } = it;
    const top = (it.s * HOUR) / 60, height = Math.max(((it.e - it.s) * HOUR) / 60 - 2, 18);
    const w = 100 / it.n;
    return `<div class="ev${cls(x)}${height < 36 ? " short" : ""}" data-key="${esc(x.key)}" tabindex="0" title="${esc(tip(x))}"
      style="--ch:${hue(x)};top:${top}px;height:${height}px;left:calc(${it.col * w}% + 2px);width:calc(${w}% - 4px)">
      <div class="ev-t">${esc(label(x))}${prog(x)}</div><div class="ev-time">${esc(timeText(x))}</div>
      ${x.done ? "" : `<div class="ev-rs" data-rs></div>`}</div>`;
  }

  function timeGrid(days) {
    const today = todayIso();
    const dow = fmt({ weekday: "short" });
    const heads = days.map((d) => `<button class="tg-dh${iso(d) === today ? " today" : ""}" data-goday="${iso(d)}"><span>${esc(dow.format(d))}</span><b>${d.getDate()}</b></button>`).join("");
    const alldays = days.map((d) => {
      const k = iso(d);
      return `<div class="tg-ad" data-drop="${k}" data-allday="1">${(M.byDay[k] || []).filter((x) => !x.time).map(chip).join("")}</div>`;
    }).join("");
    const cols = days.map((d) => {
      const k = iso(d);
      const evs = layout((M.byDay[k] || []).filter((x) => x.time).map((x) => {
        const { s, e } = span(x);
        return { x, s, e: Math.min(Math.max(e, s + 25), DAY_MIN) };
      }));
      return `<div class="tg-col${k === today ? " today" : ""}" data-col="${k}">${evs.map(block).join("")}
        ${k === today ? `<div class="tg-now" style="top:${(nowMin() * HOUR) / 60}px"></div>` : ""}</div>`;
    }).join("");
    const hours = [...Array(24)].map((_, i) => `<span style="top:${i * HOUR}px">${i ? esc(hourLabel(i)) : ""}</span>`).join("");
    return `<div class="tg" style="--days:${days.length};--hour:${HOUR}px">
      <div class="tg-row tg-heads"><span class="tg-gut"></span>${heads}</div>
      <div class="tg-row tg-alldays"><span class="tg-gut">${esc(t("cal.allDay"))}</span>${alldays}</div>
      <div class="tg-scroll" id="tg-scroll"><div class="tg-row tg-body"><div class="tg-gut tg-hours">${hours}</div>${cols}</div></div></div>`;
  }

  function monthGrid(a, from) {
    const notes = new Set(S.notes.map((n) => n.path));
    const dir = dailyDir(), today = todayIso(), max = narrow() ? 2 : 3;
    const dows = [...Array(7)].map((_, i) => fmt({ weekday: "short" }).format(addDays(from, i)));
    let cells = `<span></span>${dows.map((d) => `<span class="dow">${esc(d)}</span>`).join("")}`;
    for (let w = 0; w < 6; w++) {
      const wd = addDays(from, w * 7);
      if (w > 3 && wd.getMonth() !== a.getMonth()) break;
      const [wy, wn] = isoWeek(wd);
      cells += `<button class="wk${notes.has(`${dir}/${wy}-W${pad(wn)}.md`) ? " has" : ""}" data-week="${iso(wd)}" title="${esc(t("cal.weekNote"))} ${wy}-W${pad(wn)}">${esc(t("cal.week"))}${wn}</button>`;
      for (let i = 0; i < 7; i++) {
        const d = addDays(wd, i), k = iso(d), l = M.byDay[k] || [];
        cells += `<div class="cal-day${d.getMonth() !== a.getMonth() ? " out" : ""}${k === today ? " today" : ""}" data-drop="${k}" data-cell="${k}">
          <div class="cd-head"><button class="n" data-goday="${k}">${d.getDate()}</button>${notes.has(`${dir}/${k}.md`) ? `<span class="dot" title="${esc(t("cal.dayNote"))}"></span>` : ""}</div>
          ${l.slice(0, max).map(chip).join("")}
          ${l.length > max ? `<button class="more" data-goday="${k}">${esc(t("cal.more", { n: l.length - max }))}</button>` : ""}</div>`;
      }
    }
    return `<div class="cal-grid">${cells}</div>`;
  }

  function agendaRow(x, withDate = false) {
    return `<div class="ag-ev${cls(x)}" data-key="${esc(x.key)}" tabindex="0" style="--ch:${hue(x)}">
      <input type="checkbox" data-toggle ${x.done ? "checked" : ""} aria-label="${esc(t("cal.markDone"))}">
      <span class="ag-time">${esc(timeText(x))}</span><span class="bar"></span>
      <span class="tx">${withDate ? `<small>${esc(x.date)}</small> ` : ""}${esc(label(x))}${prog(x)}</span><span class="ag-note">${esc(stem(x.path))}</span></div>`;
  }

  function agenda(from, overdue) {
    const today = todayIso();
    const dayFmt = fmt({ weekday: "short", month: "short" });
    let html = "";
    if (overdue.length) {
      html += `<div class="ag-day late"><div class="ag-date"><b>!</b><span>${esc(t("cal.overdue"))}</span></div>
        <div class="ag-list">${overdue.map((x) => agendaRow(x, true)).join("")}</div></div>`;
    }
    for (let i = 0; i < 30; i++) {
      const d = addDays(from, i), k = iso(d), l = M.byDay[k] || [];
      if (!l.length) continue;
      html += `<div class="ag-day${k === today ? " today" : ""}"><button class="ag-date" data-goday="${k}"><b>${d.getDate()}</b><span>${esc(dayFmt.format(d))}</span></button>
        <div class="ag-list">${l.map(agendaRow).join("")}</div></div>`;
    }
    return html || `<p class="page-empty">${esc(t("cal.agendaEmpty"))}</p>`;
  }

  function title(v, a, from, to) {
    if (v === "month") return fmt({ month: "long", year: "numeric" }).format(a);
    if (v === "day") return fmt({ weekday: narrow() ? "short" : "long", day: "numeric", month: "long", year: "numeric" }).format(a);
    const f = fmt({ day: "numeric", month: "short" });
    return `${f.format(from)} – ${f.format(to)} ${to.getFullYear()}`;
  }

  // ------------------------------------------------------------ the page
  let overdueRows = [];
  async function showCalendar() {
    const live = beginPage("calendar", t("nav.calendar"));
    const v = view(), a = anchor();
    const [from, to] = range(v, a);
    let m = model([]);
    overdueRows = [];
    try {
      const q = [api("GET", `/api/tasks?done=1&from=${iso(from)}&to=${iso(to)}`)];
      if (v === "agenda" && iso(a) === todayIso()) q.push(api("GET", `/api/tasks?to=${iso(addDays(a, -1))}`));
      const [r, o] = await Promise.all(q);
      m = model(r.tasks);
      if (o) overdueRows = model(o.tasks).tasks.filter((x) => x.parent == null || x.due || x.scheduled);
    } catch (e) { if (live()) fail(e); }
    if (!live()) return;
    M = m;
    for (const x of overdueRows) if (!M.byKey.has(x.key)) M.byKey.set(x.key, x);
    const days = v === "day" ? [a] : v === "week" ? [...Array(7)].map((_, i) => addDays(from, i)) : [];
    const notes = new Set(S.notes.map((n) => n.path));
    const [wy, wn] = isoWeek(a);
    const notePath = v === "month" ? `${dailyDir()}/${a.getFullYear()}-${pad(a.getMonth() + 1)}.md` : v === "week" ? `${dailyDir()}/${wy}-W${pad(wn)}.md` : `${dailyDir()}/${iso(a)}.md`;
    const noteLabel = t(v === "month" ? "cal.monthNote" : v === "week" ? "cal.weekNote" : "cal.dayNote");
    const scroll = $("#tg-scroll")?.scrollTop;
    page().innerHTML = `<div class="cal cal-${v}">
      <div class="cal-head">
        <button class="btn outlined" id="cal-today" title="${esc(t("cal.today"))} (t)">${esc(t("cal.today"))}</button>
        <button class="icon-btn" id="cal-prev" title="←">${I("chevron_left")}</button>
        <button class="icon-btn" id="cal-next" title="→">${I("chevron_right")}</button>
        <button class="month headline-small" id="cal-title" title="${esc(noteLabel)}">${esc(title(v, a, from, to))}${notes.has(notePath) ? " •" : ""}</button>
        <div class="segmented cal-views" role="tablist">${VIEWS.map((x) => `<button type="button" data-view="${x}" class="${x === v ? "on" : ""}" title="${esc(t("cal.view." + x))} (${x[0]})">${esc(t("cal.view." + x))}</button>`).join("")}</div>
        <button class="btn filled" id="cal-add" title="${esc(t("cal.new"))} (c)">${I("add")}<span>${esc(t("cal.new"))}</span></button>
      </div>
      <div class="cal-body">${v === "month" ? monthGrid(a, from) : v === "agenda" ? agenda(from, overdueRows) : timeGrid(days)}</div>
      <p class="cal-keys body-small muted">${esc(t("cal.keys"))}</p></div>`;
    const sc = $("#tg-scroll");
    if (sc) {
      sc.scrollTop = scroll ?? S.calScroll ?? Math.max(0, ((days.some((d) => iso(d) === todayIso()) ? nowMin() - 120 : 7 * 60) * HOUR) / 60);
      sc.onscroll = () => { S.calScroll = sc.scrollTop; };
    }
    $("#cal-today").onclick = () => { S.calDate = null; showCalendar(); };
    $("#cal-prev").onclick = () => step(-1);
    $("#cal-next").onclick = () => step(1);
    $("#cal-title").onclick = () => openPeriod(v === "month" || v === "week" ? v : "day", iso(a));
    const today = todayIso(), first = v === "month" ? new Date(a.getFullYear(), a.getMonth(), 1) : a;
    const inView = today >= iso(first) && today <= iso(to);
    $("#cal-add").onclick = () => openCreate({ date: v === "day" ? iso(a) : inView ? today : iso(first), allDay: v === "month" || v === "agenda" });
    wire();
  }

  // ------------------------------------------------------------ pointer: open, drag, resize, create
  let lastDrag = 0;
  function wire() {
    const p = page();
    p.onclick = (e) => {
      if (Date.now() - lastDrag < 400) return;
      const vb = e.target.closest("[data-view]");
      if (vb) return setView(vb.dataset.view);
      const g = e.target.closest("[data-goday]");
      if (g) { store.set("calView", "day"); return setAnchor(parseIso(g.dataset.goday)); }
      const w = e.target.closest("[data-week]");
      if (w) return openPeriod("week", w.dataset.week);
      if (e.target.closest("[data-key], button, input, a")) return;
      const ad = e.target.closest(".tg-ad");
      if (ad) return openCreate({ date: ad.dataset.drop, allDay: true });
      const cell = e.target.closest("[data-cell]");
      if (cell) {
        if (narrow()) { store.set("calView", "day"); return setAnchor(parseIso(cell.dataset.cell)); }
        return openCreate({ date: cell.dataset.cell, allDay: true });
      }
    };
    p.onchange = async (e) => {
      const cb = e.target.closest("[data-toggle]");
      if (!cb) return;
      const x = M.byKey.get(cb.closest("[data-key]").dataset.key);
      if (x) await toggle(x);
    };
    p.onpointerdown = (e) => {
      if (e.button !== 0 || e.target.closest("input, button")) return;
      const el = e.target.closest("[data-key]");
      if (el) return eventDrag(e, el);
      const col = e.target.closest(".tg-col");
      if (col) slotDrag(e, col);
    };
  }

  // A long press starts a drag on touch screens; until then the page scrolls as usual.
  function pointerSession(e, { onMove, onEnd, onTap }) {
    const st = { x0: e.clientX, y0: e.clientY, active: false, armed: e.pointerType !== "touch", done: false };
    const timer = st.armed ? null : setTimeout(() => { st.armed = true; navigator.vibrate?.(10); }, 380);
    const block = (ev) => { if (st.armed) ev.preventDefault(); };
    const end = (ev, cancelled) => {
      if (st.done) return;
      st.done = true;
      clearTimeout(timer);
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", cancel);
      removeEventListener("touchmove", block);
      document.body.classList.remove("cal-dragging");
      if (st.active) { lastDrag = Date.now(); onEnd(ev, cancelled); }
      else if (!cancelled) onTap(ev);
    };
    const move = (ev) => {
      if (!st.active) {
        if (Math.hypot(ev.clientX - st.x0, ev.clientY - st.y0) < 6) return;
        if (!st.armed) return end(ev, true); // a scroll, not a drag
        st.active = true;
        document.body.classList.add("cal-dragging");
      }
      ev.preventDefault();
      onMove(ev);
    };
    const up = (ev) => end(ev, false);
    const cancel = (ev) => end(ev, true);
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", cancel);
    addEventListener("touchmove", block, { passive: false });
  }

  const colAt = (ev) => document.elementFromPoint(ev.clientX, ev.clientY)?.closest(".tg-col, [data-drop]");
  const minAt = (col, ev, off = 0) => (ev.clientY - col.getBoundingClientRect().top) * 60 / HOUR - off;

  function ghost(col, s, e, text) {
    document.querySelectorAll(".ev-ghost").forEach((g) => g.parentElement !== col && g.remove());
    let g = col.querySelector(".ev-ghost");
    if (!g) { g = document.createElement("div"); g.className = "ev-ghost"; col.append(g); }
    g.style.top = `${(s * HOUR) / 60}px`;
    g.style.height = `${Math.max(((e - s) * HOUR) / 60 - 2, 14)}px`;
    g.textContent = text;
  }
  const clearGhosts = () => {
    document.querySelectorAll(".ev-ghost").forEach((g) => g.remove());
    document.querySelectorAll(".drop-on").forEach((c) => c.classList.remove("drop-on"));
  };

  function eventDrag(e, el) {
    const x = M.byKey.get(el.dataset.key);
    if (!x) return;
    const resize = !!e.target.closest("[data-rs]");
    const box = el.getBoundingClientRect();
    const off = x.time && el.classList.contains("ev") ? ((e.clientY - box.top) * 60) / HOUR : 0;
    const { s: s0, e: e0 } = x.time ? span(x) : { s: 0, e: 60 };
    const dur = x.end ? e0 - s0 : 60;
    const homeCol = el.closest(".tg-col");
    let target = null;
    pointerSession(e, {
      onTap: () => openEditor(x),
      onMove: (ev) => {
        el.classList.add("dragging");
        clearGhosts();
        if (resize && homeCol) {
          const end = Math.min(Math.max(snap(minAt(homeCol, ev)), s0 + SNAP), DAY_MIN - 1);
          target = { kind: "resize", end };
          ghost(homeCol, s0, end, `${fromMin(s0)} – ${fromMin(end)}`);
          return;
        }
        const c = colAt(ev);
        if (!c) { target = null; return; }
        if (c.classList.contains("tg-col")) {
          let s = snap(minAt(c, ev, off));
          s = Math.min(Math.max(s, 0), DAY_MIN - SNAP);
          target = { kind: "time", date: c.dataset.col, s };
          ghost(c, s, Math.min(s + dur, DAY_MIN), x.end || !x.time ? `${fromMin(s)} – ${fromMin(Math.min(s + dur, DAY_MIN - 1))}` : fromMin(s));
        } else {
          c.classList.add("drop-on");
          target = { kind: "day", date: c.dataset.drop, allDay: !!c.dataset.allday };
        }
      },
      onEnd: async (_ev, cancelled) => {
        el.classList.remove("dragging");
        clearGhosts();
        if (cancelled || !target) return;
        const b = {};
        if (target.kind === "resize") b.end = fromMin(target.end);
        else if (target.kind === "time") {
          if (target.date !== x.date) b.due = target.date;
          b.start = fromMin(target.s);
          if (x.end || !x.time) b.end = fromMin(Math.min(target.s + dur, DAY_MIN - 1));
          if (b.start === x.time && (b.end ?? x.end) === x.end) { delete b.start; delete b.end; }
        } else {
          if (target.date !== x.date) b.due = target.date;
          if (target.allDay && x.time) b.start = "";
        }
        if (Object.keys(b).length) await edit(x, b, t("cal.moved"));
      },
    });
  }

  function slotDrag(e, col) {
    const s0 = Math.floor(minAt(col, e) / 30) * 30;
    let range = [s0, s0 + 60];
    pointerSession(e, {
      onTap: () => openCreate({ date: col.dataset.col, start: fromMin(s0), end: fromMin(Math.min(s0 + 60, DAY_MIN - 1)) }),
      onMove: (ev) => {
        const m = snap(minAt(col, ev));
        range = m >= s0 ? [s0, Math.max(m, s0 + SNAP)] : [Math.max(m, 0), s0 + 30];
        range[1] = Math.min(range[1], DAY_MIN - 1);
        ghost(col, range[0], range[1], `${fromMin(range[0])} – ${fromMin(range[1])}`);
      },
      onEnd: (_ev, cancelled) => {
        clearGhosts();
        if (!cancelled) openCreate({ date: col.dataset.col, start: fromMin(range[0]), end: fromMin(range[1]) });
      },
    });
  }

  // ------------------------------------------------------------ writes
  const ref = (x) => ({ path: x.path, line: x.line, raw: x.raw });
  async function after(msg) {
    if (msg) toast(msg);
    refreshTaskBadge();
    if (onPage("calendar")) await showCalendar();
  }
  async function edit(x, body, msg = t("cal.saved")) {
    try { await api("POST", "/api/tasks/edit", { ...ref(x), ...body }); }
    catch (e) { fail(e); }
    await after(msg);
  }
  async function toggle(x) {
    try { await api("POST", "/api/tasks/toggle", ref(x)); } catch (e) { fail(e); }
    await after();
  }

  // ------------------------------------------------------------ dialogs
  const dlg = () => $("#cal-dialog");
  const form = () => $("#cal-form");
  function fields(v) {
    return `
      <label class="text-field"><input id="ce-text" required placeholder=" " autocomplete="off" value="${esc(v.text || "")}"><span>${esc(t("cal.titleField"))}</span></label>
      <div class="ce-row">
        <label class="ce-f"><span class="label-medium muted">${esc(t("cal.date"))}</span><input type="date" id="ce-date" value="${esc(v.date || "")}"></label>
        <label class="switch-row label-large ce-allday"><input type="checkbox" id="ce-allday" ${v.allDay ? "checked" : ""}><span class="switch"></span><span>${esc(t("cal.allDay"))}</span></label>
      </div>
      <div class="ce-row" id="ce-times" ${v.allDay ? "hidden" : ""}>
        <label class="ce-f"><span class="label-medium muted">${esc(t("cal.start"))}</span><input type="time" id="ce-start" step="300" value="${esc(v.start || "")}"></label>
        <label class="ce-f"><span class="label-medium muted">${esc(t("cal.end"))}</span><input type="time" id="ce-end" step="300" value="${esc(v.end || "")}"></label>
      </div>
      <label class="select-field"><span class="label-medium muted">${esc(t("cal.priority"))}</span>
        <select id="ce-prio">${PRIOS.map(([p, k]) => `<option value="${p}" ${p === (v.priority || 0) ? "selected" : ""}>${esc(t(k))}</option>`).join("")}</select></label>`;
  }
  function wireFields() {
    const allDay = $("#ce-allday"), st = $("#ce-start"), en = $("#ce-end");
    allDay.onchange = () => {
      $("#ce-times").hidden = allDay.checked;
      if (!allDay.checked && !st.value) {
        const n = Math.min(Math.ceil((nowMin() + 1) / 60) * 60, 23 * 60);
        st.value = fromMin(n);
        en.value = fromMin(Math.min(n + 60, DAY_MIN - 1));
      }
    };
    let prev = st.value;
    st.onchange = () => {
      // Moving the start moves the end along, like other calendars.
      if (st.value && en.value && prev) en.value = fromMin(Math.min(toMin(en.value) + toMin(st.value) - toMin(prev), DAY_MIN - 1));
      else if (st.value && !en.value) en.value = fromMin(Math.min(toMin(st.value) + 60, DAY_MIN - 1));
      prev = st.value;
    };
  }
  const read = () => ({
    text: $("#ce-text").value.trim(),
    date: $("#ce-date").value,
    allDay: $("#ce-allday").checked || !$("#ce-start").value,
    start: $("#ce-start").value,
    end: $("#ce-end").value,
    priority: +$("#ce-prio").value,
  });
  function show(html) {
    const d = dlg();
    const f = form();
    f.innerHTML = html;
    f.onclick = f.onchange = f.onkeydown = f.onsubmit = null;
    if (!d.open) d.showModal();
  }
  const actions = (inner) => `<div class="dialog-actions">${inner}</div>`;
  const cancelBtn = () => `<button class="btn text" type="button" data-x>${esc(t("action.cancel"))}</button>`;
  function closeOn(e) { if (e.target.closest("[data-x]")) { dlg().close(); return true; } return false; }

  function openCreate(v = {}) {
    const d = { date: todayIso(), allDay: true, ...v };
    if (d.start) d.allDay = false;
    const notes = S.notes.filter((n) => n.path.toLowerCase().endsWith(".md")).slice(0, 3000);
    show(`<h2 class="headline-small">${esc(t("cal.new"))}</h2>${fields(d)}
      <label class="text-field"><input id="ce-note" list="ce-notes" placeholder=" " autocomplete="off"><span>${esc(t("cal.note"))}</span></label>
      <datalist id="ce-notes">${notes.map((n) => `<option value="${esc(n.path)}">`).join("")}</datalist>
      <p class="body-small muted">${esc(t("cal.noteHint"))}</p>
      ${actions(`${cancelBtn()}<button class="btn filled" type="submit">${esc(t("action.save"))}</button>`)}`);
    wireFields();
    $("#ce-text").focus();
    form().onclick = closeOn;
    form().onsubmit = async (e) => {
      e.preventDefault();
      const f = read();
      if (!f.text) return;
      const body = { text: f.text, due: f.date || null, priority: f.priority };
      if (!f.allDay) { body.start = f.start; if (f.end && f.end !== f.start) body.end = f.end; }
      const note = $("#ce-note").value.trim();
      if (note) body.path = note;
      try {
        const r = await api("POST", "/api/tasks", body);
        dlg().close();
        if (r.created || !S.notes.some((n) => n.path === r.path)) await loadTree().catch(() => {});
        await after(t("cal.added"));
      } catch (er) { fail(er); }
    };
  }

  function subsHtml(x) {
    const kids = M.kids.get(x.key) || [];
    const p = progress(x);
    return `<h3 class="title-small">${esc(t("cal.subtasks"))}${p ? ` <span class="pr">${p[0]}/${p[1]}</span>` : ""}</h3>
      ${p ? `<div class="ce-bar"><i style="width:${(p[0] / p[1]) * 100}%"></i></div>` : ""}
      ${kids.map((c) => `<div class="ce-sub${c.done ? " done" : ""}"><input type="checkbox" data-sub="${esc(c.key)}" ${c.done ? "checked" : ""}>
        <button type="button" class="tx" data-open="${esc(c.key)}">${esc(label(c))}${prog(c)}</button>
        ${c.time || c.due ? `<small>${esc([c.due && c.due !== x.date ? c.due : "", c.time ? timeText(c) : ""].filter(Boolean).join(" · "))}</small>` : ""}</div>`).join("")}
      <div class="ce-addsub">${I("add")}<input id="ce-subtext" placeholder="${esc(t("cal.addSub"))}" autocomplete="off"></div>`;
  }

  function openEditor(x0) {
    let x = x0;
    const kids = () => M.kids.get(x.key) || [];
    show(`<div class="ce-top"><span class="ce-dot" style="--ch:${hue(x)}"></span>
        <div class="ce-where body-medium">${esc(t("cal.in"))} <a href="#/n/${encPath(x.path)}" id="ce-open">${esc(stem(x.path))}</a></div>
        <button type="button" class="icon-btn small" data-x title="${esc(t("action.close"))}">${I("close")}</button></div>
      <label class="switch-row label-large"><input type="checkbox" id="ce-done" ${x.done ? "checked" : ""}><span class="switch"></span><span>${esc(t("cal.doneField"))}</span></label>
      ${fields({ text: x.text, date: x.date, allDay: !x.time, start: x.time, end: x.end, priority: x.priority })}
      <div class="ce-subs" id="ce-subs">${subsHtml(x)}</div>
      ${actions(`<button class="btn text ce-del" type="button" id="ce-del">${I("delete")}${esc(t("action.delete"))}</button><span class="spacer"></span>${cancelBtn()}<button class="btn filled" type="submit">${esc(t("action.save"))}</button>`)}`);
    wireFields();
    const refresh = async () => {
      await showCalendar();
      const fresh = M.byKey.get(x.key);
      if (!fresh) return dlg().close();
      x = fresh;
      $("#ce-subs").innerHTML = subsHtml(x);
    };
    const f = form();
    f.onclick = async (e) => {
      if (closeOn(e)) return;
      if (e.target.closest("#ce-open")) { dlg().close(); return; }
      const o = e.target.closest("[data-open]");
      if (o) { const c = M.byKey.get(o.dataset.open); if (c) openEditor(c); return; }
      if (e.target.closest("#ce-del")) return confirmDelete(x, kids().length);
    };
    f.onchange = async (e) => {
      const cb = e.target.closest("[data-sub]");
      if (!cb) return;
      const c = M.byKey.get(cb.dataset.sub);
      if (!c) return;
      try { await api("POST", "/api/tasks/toggle", ref(c)); } catch (er) { fail(er); }
      refreshTaskBadge();
      await refresh();
    };
    f.onkeydown = async (e) => {
      if (e.key !== "Enter" || e.target.id !== "ce-subtext") return;
      e.preventDefault();
      const text = e.target.value.trim();
      if (!text) return;
      try {
        await api("POST", "/api/tasks", { text, parent: ref(x) });
        e.target.value = "";
        await refresh();
        $("#ce-subtext")?.focus();
      } catch (er) { fail(er); }
    };
    f.onsubmit = async (e) => {
      e.preventDefault();
      const v = read(), b = {};
      if (!v.text) return;
      if (v.text !== x.text) b.text = v.text;
      if (v.date !== (x.date || "")) b.due = v.date;
      if (v.allDay) { if (x.time) b.start = ""; }
      else {
        if (v.start !== (x.time || "")) b.start = v.start;
        if (v.end !== (x.end || "") && v.end !== v.start) b.end = v.end;
      }
      if (v.priority !== x.priority) b.priority = v.priority;
      const done = $("#ce-done").checked;
      if (done !== x.done) b.done = done;
      dlg().close();
      if (Object.keys(b).length) await edit(x, b);
    };
  }

  function confirmDelete(x, n) {
    show(`<h2 class="headline-small">${esc(t("action.delete"))}</h2>
      <p class="body-medium">${esc(t("cal.deleteQ", { t: label(x) }))}</p>
      ${n ? `<label class="switch-row label-large"><input type="checkbox" id="ce-subtree" checked><span class="switch"></span><span>${esc(t("cal.deleteSubs", { n }))}</span></label>` : ""}
      ${actions(`${cancelBtn()}<button class="btn danger" type="submit">${esc(t("action.delete"))}</button>`)}`);
    form().onclick = closeOn;
    form().onsubmit = async (e) => {
      e.preventDefault();
      const subtree = !!$("#ce-subtree")?.checked;
      dlg().close();
      try { await api("POST", "/api/tasks/delete", { ...ref(x), subtree }); } catch (er) { fail(er); }
      await after(t("cal.deleted"));
    };
  }

  // ------------------------------------------------------------ keyboard & clock
  document.addEventListener("keydown", (e) => {
    if (!onPage("calendar") || e.ctrlKey || e.metaKey || e.altKey || document.querySelector("dialog[open]")) return;
    const a = document.activeElement;
    if (e.key === "Enter" && a?.dataset?.key) {
      const x = M.byKey.get(a.dataset.key);
      if (x) { e.preventDefault(); openEditor(x); }
      return;
    }
    if (a && (a.matches("input, textarea, select") || a.isContentEditable)) return;
    const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    if (k === "t") { S.calDate = null; showCalendar(); }
    else if (VIEW_KEYS[k]) setView(VIEW_KEYS[k]);
    else if (k === "ArrowLeft") step(-1);
    else if (k === "ArrowRight") step(1);
    else if (k === "c" || k === "n") $("#cal-add")?.click();
    else return;
    e.preventDefault();
  });
  setInterval(() => {
    const line = onPage("calendar") && document.querySelector(".tg-now");
    if (line) line.style.top = `${(nowMin() * HOUR) / 60}px`;
  }, 60000);

  return { showCalendar };
}
