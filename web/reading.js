export function totals(days) {
  return days.reduce((sum, day) => ({
    seconds: sum.seconds + day.seconds,
    pages: sum.pages + day.pages,
    active: sum.active + Number(day.seconds > 0 || day.pages > 0),
  }), { seconds: 0, pages: 0, active: 0 });
}

export function renderReading(panel, { daily, goal, streak_current, streak_min_seconds }, t, lang, initialCount = 7) {
  const date = new Intl.DateTimeFormat(lang, { weekday: "short", month: "short", day: "numeric" });
  const label = day => date.format(new Date(day.date + "T12:00:00"));
  function duration(s) {
    const parts = [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60];
    return parts.map((n, i) => n ? n + "\u00a0" + t("reading." + "hms"[i]) : "").filter(Boolean).join(" ") || "0 " + t("reading.m");
  }

  function draw(count) {
    const days = daily.slice(-count);
    const sum = totals(days);
    const previous = totals(daily.slice(-14, -7));
    const delta = sum.seconds - previous.seconds;
    const change = delta ? (delta > 0 ? "+" : "−") + duration(Math.abs(delta)) : "±0";
    const peak = Math.max(1, ...days.map(d => d.seconds));
    const card = (key, value) => `<div>${t("reading." + key)}<strong>${value}</strong></div>`;
    panel.innerHTML = `
      <div class="segmented">${[7, 30].map(n => `<button data-count="${n}" aria-pressed="${count === n}" class="${count === n ? "on" : ""}">${t(n === 7 ? "reading.week" : "reading.month")}</button>`).join("")}</div>
      <div class="reading-summary">
        ${card("time", duration(sum.seconds))}${card("pages", sum.pages)}
        ${card("days", sum.active + " / " + count)}${card("streak", streak_current)}
      </div>
      ${count === 7 ? `<p><span class="pill today">${change}</span> ${t("reading.previous")} · ${duration(previous.seconds)} · ${previous.pages} ${t("reading.pages").toLocaleLowerCase(lang)}</p>` : ""}
      <h3>${goal.year} · ${goal.done}${goal.target ? " / " + goal.target : ""} ${t("reading.books")}</h3>
      ${goal.target ? `<progress max="${goal.target}" value="${goal.done}" aria-label="${goal.year} · ${t("reading.books")}"></progress>` : ""}
      <h3>${t("reading.time")} · ${label(days[0])} – ${label(days.at(-1))}</h3>
      ${sum.active ? `<p>${t("reading.hint")}</p>` : ""}
      ${sum.active ? days.reverse().map(d => `
        <div class="reading-day">
          <a href="#/date/${d.date}" title="${t("reading.note")}">${label(d)}</a>
          <span aria-hidden="true"><i style="width:${d.seconds / peak * 100}%"></i></span>
          <b>${duration(d.seconds)}</b><small>${d.pages} ${t("reading.pages").toLocaleLowerCase(lang)}</small>
        </div>`).join("") : `<p>${t("reading.empty")}</p>`}
      <p>${t("reading.minimum", { time: duration(streak_min_seconds) })} ${t("reading.info")}</p>`;
    panel.querySelectorAll("[data-count]").forEach(button => {
      button.onclick = () => {
        draw(Number(button.dataset.count));
        panel.querySelector('[aria-pressed="true"]').focus({ preventScroll: true });
      };
    });
  }
  draw(initialCount);
}
