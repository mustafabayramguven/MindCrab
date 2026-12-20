import { $, esc, api, boot, toast } from "/crab-shell.js";

function setTab(tab) {
  document.querySelectorAll(".nav-item[data-tab]").forEach((el) => el.classList.toggle("on", el.dataset.tab === tab));
}

async function updateBadge() {
  try {
    const { pending } = await api("GET", "/api/pending");
    const b = $("#pending-badge");
    b.hidden = !pending.length;
    b.textContent = pending.length || "";
  } catch {}
}

async function showReview() {
  setTab("review");
  $("#page-title").textContent = "İnceleme (Review)";
  const [{ pending }, review] = await Promise.all([api("GET", "/api/pending"), api("GET", "/api/memory-review")]);
  const b = $("#pending-badge");
  b.hidden = !pending.length;
  b.textContent = pending.length || "";
  const page = $("#page-view");
  page.innerHTML = `
    <div class="int-wrap">
      <h3>Onay bekleyen gerçekler (${pending.length})</h3>
      ${pending.length ? pending.map((f) => `
        <div class="int-card">
          <div><strong>${esc(f.fact)}</strong></div>
          <div class="muted body-small">${esc(f.source)} · ${esc(f.topic || "Inbox")}</div>
          <div class="int-actions">
            <button class="btn filled" data-approve="${f.id}">Onayla</button>
            <button class="btn text" data-reject="${f.id}">Reddet</button>
          </div>
        </div>
      `).join("") : `<p class="muted">Bekleyen gerçek yok.</p>`}
      <h3 style="margin-top:24px;">Bellek hijyeni (${review.facts || 0} gerçek)</h3>
      <div class="int-card">
        <div class="body-small">Tekrar adayı: ${(review.duplicates || []).length} · Eski: ${(review.old || []).length} · Güncelliğini yitirmiş: ${(review.stale || []).length}</div>
      </div>
    </div>`;
  page.querySelectorAll("[data-approve]").forEach((btn) => btn.addEventListener("click", async () => {
    await api("POST", `/api/pending/${btn.dataset.approve}/approve`, {});
    toast("Kaydedildi"); showReview();
  }));
  page.querySelectorAll("[data-reject]").forEach((btn) => btn.addEventListener("click", async () => {
    await api("POST", `/api/pending/${btn.dataset.reject}/reject`);
    showReview();
  }));
}

async function showActivity() {
  setTab("activity");
  $("#page-title").textContent = "AI Aktivite";
  const { activity } = await api("GET", "/api/activity?ai=true&limit=80");
  const page = $("#page-view");
  page.innerHTML = `
    <div class="int-wrap">
      ${activity.length ? activity.map((a) => `
        <div class="int-card">
          <div class="int-row">
            <div><strong>${esc(a.kind)}</strong> · ${esc(a.path)}<div class="muted body-small">${esc(a.source)} · ${new Date(a.ts).toLocaleString()}</div></div>
            <button class="btn tonal" data-undo="${a.id}">Geri al</button>
          </div>
        </div>
      `).join("") : `<p class="muted">Henüz AI değişikliği yok.</p>`}
    </div>`;
  page.querySelectorAll("[data-undo]").forEach((btn) => btn.addEventListener("click", async () => {
    await api("POST", `/api/activity/${btn.dataset.undo}/undo`);
    toast("Geri alındı"); showActivity();
  }));
}

async function showConnections() {
  setTab("connections");
  $("#page-title").textContent = "Bağlantılar (MCP & .mcpignore)";
  const [info, { connections }, ignore] = await Promise.all([
    api("GET", "/api/mcp-info"),
    api("GET", "/api/connections"),
    api("GET", "/api/ai-ignore"),
  ]);
  const page = $("#page-view");
  page.innerHTML = `
    <div class="int-wrap">
      <div class="int-card">
        <strong>Ana MCP Uç Noktası</strong>
        <code class="int-code">${esc(info.endpoint)}</code>
        <div class="muted body-small">Profil: ${esc(info.profile)} · Salt okunur: ${info.read_only ? "evet" : "hayır"}</div>
      </div>
      <div class="int-card">
        <div class="int-row"><strong>Özel Bağlantılar (${connections.length})</strong><button class="btn filled" id="new-conn">+ Yeni bağlantı</button></div>
        ${connections.map((c) => `
          <div class="int-row" style="padding:6px 0;border-top:1px solid var(--outline-variant);">
            <div><strong>${esc(c.name)}</strong> <span class="muted body-small">${esc(c.profile)} · ${esc(c.token_hint)}</span></div>
            <button class="btn text" data-del-conn="${c.id}">Sil</button>
          </div>
        `).join("")}
      </div>
      <div class="int-card">
        <strong>.mcpignore (AI'dan gizli yollar)</strong>
        <textarea id="ignore-text" class="int-textarea">${esc(ignore.text || "")}</textarea>
        <div class="int-actions"><button class="btn filled" id="save-ignore">Kaydet</button><span class="muted body-small">${(ignore.hidden || []).length} gizli not</span></div>
      </div>
    </div>`;
  $("#new-conn").addEventListener("click", async () => {
    const name = prompt("Bağlantı adı (ör: claude-code):");
    if (!name?.trim()) return;
    const profile = prompt("Profil (manual / review / smart / autonomous):", "smart") || "manual";
    const r = await api("POST", "/api/connections", { name: name.trim(), profile });
    alert(`Token (bir kez gösterilir):\n${r.token}`);
    showConnections();
  });
  page.querySelectorAll("[data-del-conn]").forEach((btn) => btn.addEventListener("click", async () => {
    await api("DELETE", `/api/connections/${btn.dataset.delConn}`);
    showConnections();
  }));
  $("#save-ignore").addEventListener("click", async () => {
    await api("PUT", "/api/ai-ignore", { text: $("#ignore-text").value });
    toast("Kaydedildi"); showConnections();
  });
}

async function showSearch() {
  setTab("search");
  $("#page-title").textContent = "Anlamsal & Hibrit Arama";
  const st = await api("GET", "/api/embed-status");
  const page = $("#page-view");
  page.innerHTML = `
    <div class="int-wrap">
      <div class="int-card">
        <strong>Embedding durumu:</strong> ${st.enabled ? `${esc(st.model)} (${st.done}/${st.total})` : "Devre dışı (MINDCRAB_EMBED_URL ayarlanmadı)"}
        ${st.error ? `<div class="error-text body-small">${esc(st.error)}</div>` : ""}
      </div>
      <form id="sem-form" class="int-row">
        <input id="sem-q" class="int-input" placeholder="Anlam veya anahtar kelimeyle ara…" required>
        <button class="btn filled" type="submit">Ara</button>
      </form>
      <div id="sem-results"></div>
    </div>`;
  $("#sem-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const res = await api("GET", `/api/search?q=${encodeURIComponent($("#sem-q").value)}&mode=auto`);
    $("#sem-results").innerHTML = `<div class="muted body-small" style="margin:8px 0;">Mod: ${esc(res.mode)} (${(res.hits || []).length} sonuç)</div>` +
      (res.hits || []).map((h) => `<div class="int-card"><strong>${esc(h.title || h.path)}</strong><div class="muted body-small">${esc(h.path)}</div></div>`).join("");
  });
}

async function route() {
  const h = location.hash || "#/review";
  if (h.startsWith("#/activity")) await showActivity();
  else if (h.startsWith("#/connections")) await showConnections();
  else if (h.startsWith("#/search")) await showSearch();
  else await showReview();
}

boot({
  appName: "intcrab",
  hue: 315,
  onReady: async () => {
    window.addEventListener("hashchange", route);
    await updateBadge();
    await route();
  },
});
