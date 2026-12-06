// Giao diện popup: chỉ hiển thị trạng thái do lõi Rust gửi sang và gọi lệnh.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let state = null;
const pendingClaim = new Set(); // quà đã bấm "Nhận" một lần, chờ bấm lần hai để xác nhận

const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const WD = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];
const pad = (n) => String(n).padStart(2, "0");

function fmtReset(v) {
  if (!v) return "";
  // Claude trả chuỗi ISO; Codex trả số giây Unix.
  const d = typeof v === "number" ? new Date(v * 1000) : new Date(v);
  if (isNaN(d)) return "";
  const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  const today = new Date();
  const tomorrow = new Date(today); tomorrow.setDate(today.getDate() + 1);
  if (d.toDateString() === today.toDateString()) return `${hm} hôm nay`;
  if (d.toDateString() === tomorrow.toDateString()) return `${hm} ngày mai`;
  return `${hm} ${WD[d.getDay()]} ${pad(d.getDate())}/${pad(d.getMonth() + 1)}`;
}
const fmtDay = (iso) => { const d = new Date(iso); return isNaN(d) ? "" : `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()}`; };
const level = (p) => (p >= 90 ? "lvl-danger" : p >= 70 ? "lvl-warn" : "");

// Đếm ngược tới lúc reset, dạng gọn: "2 ngày", "1h46", "46 phút", "sắp reset".
function fmtCountdown(v) {
  if (v == null) return "";
  const d = typeof v === "number" ? new Date(v * 1000) : new Date(v);
  if (isNaN(d)) return "";
  let s = Math.round((d.getTime() - Date.now()) / 1000);
  if (s <= 0) return "sắp reset";
  const day = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (day > 0) return `${day} ngày`;
  if (h > 0) return `${h}h${pad(m)}`;
  return `${m} phút`;
}

// Phần thời gian đã trôi của chu kỳ (0..1): dùng để vẽ vạch nhịp độ trên vòng.
function elapsedFrac(r) {
  const win = r.window_secs || 0;
  if (!win || r.resets_at == null) return null;
  const reset = typeof r.resets_at === "number" ? r.resets_at * 1000 : Date.parse(r.resets_at);
  if (isNaN(reset)) return null;
  const remain = (reset - Date.now()) / 1000;
  return Math.max(0, Math.min(1, (win - remain) / win));
}

// Vạch nhịp độ: đánh dấu % thời gian đã trôi. Vòng (quota) vượt vạch = đang đốt nhanh hơn nhịp.
function paceTick(r) {
  const f = elapsedFrac(r);
  if (f == null) return "";
  const a = f * 2 * Math.PI - Math.PI / 2; // từ đỉnh, theo chiều kim đồng hồ (khớp hướng vòng)
  const cx = 18, cy = 18, r1 = 11.6, r2 = 18.6;
  const x1 = (cx + r1 * Math.cos(a)).toFixed(2), y1 = (cy + r1 * Math.sin(a)).toFixed(2);
  const x2 = (cx + r2 * Math.cos(a)).toFixed(2), y2 = (cy + r2 * Math.sin(a)).toFixed(2);
  return `<line class="g-pace" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}"/>`;
}

// Màu gradient cho vòng theo mức/nhà cung cấp (đồng bộ với cửa sổ nổi).
const RING_GRAD = {
  claude: ["#f0a07e", "#c45a37"],
  codex: ["#4fe0bd", "#0f9074"],
  warn: ["#f2c655", "#c7851a"],
  danger: ["#ff8f7c", "#d23b2c"],
};
let gradSeq = 0;
function ringGrad(p, isCodex) {
  const k = p >= 90 ? "danger" : p >= 70 ? "warn" : isCodex ? "codex" : "claude";
  const id = "rg" + gradSeq++;
  const [a, b] = RING_GRAD[k];
  return { id, def: `<linearGradient id="${id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>` };
}

// Một hạn mức = một vòng tròn (ring gauge): gradient phát sáng, % to ở giữa, vòng quét có hoạt ảnh.
function gauge(r, isCodex, idx) {
  const p = Math.round(r.percent || 0);
  const w = Math.min(p, 100); // vòng và màu luôn theo % ĐÃ DÙNG
  const rem = state && state.settings && state.settings.show_remaining;
  const shown = rem ? Math.max(0, 100 - p) : p; // số ở giữa: còn lại hoặc đã dùng
  const full = fmtReset(r.resets_at); // tooltip đầy đủ
  const cd = fmtCountdown(r.resets_at); // đếm ngược hiển thị dưới vòng
  const warn = p >= 90 ? `<span class="warnmark">⚠</span>` : "";
  const f = elapsedFrac(r);
  const over = f != null && w / 100 > f + 0.03; // đốt nhanh hơn nhịp (ngưỡng 3% cho đỡ nhiễu)
  const pace = f == null ? "" : ` · nhịp ${Math.round(f * 100)}%${over ? " (đang đốt nhanh)" : ""}`;
  const g = ringGrad(p, isCodex);
  return `<div class="gauge-item ${level(p)}${over ? " over-pace" : ""}" style="--i:${idx || 0}" title="${esc(r.title)}${full ? ` · reset ${esc(full)}` : ""}${pace}">
    <div class="gauge-wrap">
      <svg class="gauge" viewBox="0 0 36 36" aria-hidden="true"><defs>${g.def}</defs>
        <circle class="g-track" cx="18" cy="18" r="15.9155"/>
        <circle class="g-fill" cx="18" cy="18" r="15.9155" stroke="url(#${g.id})" style="--p:${w}"/>
        <circle class="g-dot" cx="18" cy="2.0845" r="1.35"/>
        ${paceTick(r)}
      </svg>
      <div class="g-num tnum">${warn}<span class="g-pct" data-to="${shown}"><span class="g-val">${shown}</span><small>%</small></span></div>
    </div>
    <div class="g-label">${esc(r.title)}${rem ? " (còn)" : ""}</div>
    ${cd ? `<div class="g-reset tnum">↻ ${esc(cd)}</div>` : ""}
  </div>`;
}

function giftRow(acc, g) {
  const key = `${acc.id}|${g ? g.id : "juniper"}`;
  const usable = g ? g.usable : true;
  const confirm = pendingClaim.has(key);
  const label = g ? g.label : "Lượt reset giới hạn miễn phí";
  const sub = g ? `Còn ${g.resets_left} lượt${g.ends_at ? ` · hạn ${fmtDay(g.ends_at)}` : ""}` : "";
  const btn = acc.claiming ? "…" : confirm ? "Dùng ngay?" : "Nhận";
  const title = usable ? "Quà dùng một lần, xóa giới hạn ngay" : (g && g.reason) || "Chưa dùng được lúc này";
  return `<div class="gift"><span class="ico">🎁</span>
    <div class="txt">${esc(label)}${sub ? `<div class="sub">${esc(sub)}</div>` : ""}</div>
    <button class="claim ${confirm ? "confirm" : ""}" data-claim="${esc(key)}" ${!usable || acc.claiming ? "disabled" : ""} title="${esc(title)}">${btn}</button>
  </div>`;
}

// Ô chọn hồ sơ Chrome + nút mở nhanh (chỉ cho tài khoản Claude), để đổi tài khoản Claude-in-Chrome.
function chromeControl(acc) {
  if (acc.provider === "codex") return "";
  const profs = state.chrome_profiles || [];
  if (!profs.length) return "";
  const opts = ['<option value="">— hồ sơ Chrome —</option>']
    .concat(profs.map((p) => `<option value="${esc(p.dir)}"${p.dir === acc.chrome_profile ? " selected" : ""}>${esc(p.name)}${p.email ? ` (${esc(p.email)})` : ""}</option>`))
    .join("");
  return `<div class="chrome">
    <select class="chrome-pick" data-acc="${esc(acc.id)}" title="Hồ sơ Chrome đã đăng nhập claude.ai cho tài khoản này">${opts}</select>
    <button class="small chrome-open" data-acc="${esc(acc.id)}" ${acc.chrome_profile ? "" : "disabled"} title="Mở Chrome hồ sơ này để đổi tài khoản Claude-in-Chrome">Mở Chrome</button>
  </div>`;
}

function card(acc, ci) {
  const u = acc.usage;
  const isCodex = acc.provider === "codex";
  const src = isCodex ? "theo Codex" : acc.from_claude_code ? "theo Claude Code" : "";
  // Badge gói (như OneNotch): Codex → "Plus"/"Pro" tách từ org_name; Claude chưa có tầng gói nên bỏ.
  const planRaw = isCodex ? (acc.org_name || "").replace(/^ChatGPT\s*/i, "").trim() : "";
  const planChip = planRaw && planRaw.toLowerCase() !== "codex" ? `<span class="badge plan">${esc(planRaw)}</span>` : "";
  const sub = isCodex ? src : [acc.org_name, src].filter(Boolean).join(" · ");
  let body = "";
  if (u) {
    if (u.rows.length) body += `<div class="gauges g${Math.min(u.rows.length, 3)}">${u.rows.map((r, i) => gauge(r, isCodex, i)).join("")}</div>`;
    if (u.note) body += `<div class="note">${esc(u.note)}</div>`;
    body += u.gifts.map((g) => giftRow(acc, g)).join("");
    if (u.juniper) body += giftRow(acc, null);
  } else if (!acc.error) {
    body += `<div class="row"><span class="spinner"></span></div>`;
  }
  if (acc.error) {
    // 429 (giới hạn tần suất) không phải lỗi nặng → hiện dạng thông tin nhẹ, không đỏ.
    const soft = /giới hạn tần suất/.test(acc.error);
    body += `<div class="${soft ? "info" : "error"}">${esc(acc.error)}</div>`;
  }
  if (acc.message) body += `<div class="info">${esc(acc.message)}</div>`;
  body += chromeControl(acc);
  return `<div class="card prov-${isCodex ? "codex" : "claude"}" style="--ci:${ci || 0}">
    <div class="head"><div class="who">
        <div class="email"><span class="badge">${isCodex ? "Codex" : "Claude"}</span>${planChip}${esc(acc.email)}</div>
        <div class="muted">${esc(sub)}</div></div>
      <button class="remove" data-remove="${esc(acc.id)}" title="Xóa tài khoản khỏi app" aria-label="Xóa tài khoản">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg></button></div>
    ${body}</div>`;
}

// Chấm trạng thái outage của nhà cung cấp (xanh = ổn, vàng = sự cố nhẹ/bảo trì, đỏ = sự cố nặng).
function statusDots(st) {
  if (!st) return "";
  const dot = (label, h) => {
    if (!h || !h.indicator) return "";
    const i = h.indicator;
    const cls = i === "none" ? "ok" : i === "unknown" ? "unknown" : (i === "minor" || i === "maintenance") ? "warn" : "bad";
    return `<span class="sdot ${cls}" title="${label === "C" ? "Anthropic" : "OpenAI"}: ${esc(h.description || i)}">${label}</span>`;
  };
  return dot("C", st.claude) + dot("X", st.codex);
}

const reduceMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// Số % đếm tăng dần (easeOutCubic) đồng bộ với vòng quét; so le nhẹ giữa các vòng.
function animateNumbers(root) {
  const reduce = reduceMotion();
  root.querySelectorAll(".g-val").forEach((el, i) => {
    const to = parseInt(el.parentElement.dataset.to || "0", 10);
    if (reduce || !to) { el.textContent = to; return; }
    el.textContent = "0";
    const dur = 850;
    const start = performance.now() + Math.min(i, 6) * 60;
    function step(t) {
      if (t < start) return requestAnimationFrame(step);
      const k = Math.min(1, (t - start) / dur);
      el.textContent = Math.round(to * (1 - Math.pow(1 - k, 3)));
      if (k < 1) requestAnimationFrame(step);
    }
    requestAnimationFrame(step);
  });
}

function render() {
  if (!state) return;
  $("status-dots").innerHTML = statusDots(state.status);
  const ub = $("update-banner");
  if (state.update_version) {
    ub.hidden = false;
    ub.innerHTML = `<span>Đã có bản mới <b>${esc(state.update_version)}</b></span><button class="small" data-install>Cập nhật & khởi động lại</button>`;
  } else {
    ub.hidden = true;
  }
  $("accounts").innerHTML = state.accounts.length
    ? state.accounts.map((a, i) => card(a, i)).join("")
    : `<div class="empty">Chưa có tài khoản. Thêm từ Claude Code hoặc đăng nhập bên dưới.</div>`;
  animateNumbers($("accounts"));
  // Các phần tử dưới đây chỉ tồn tại khi modal Tùy chọn đang mở → cập nhật có bảo vệ.
  const cand = $("candidates");
  if (cand) cand.innerHTML = state.candidates
    .map((c) => `<button class="link" data-provider="${esc(c.provider)}" data-source="${esc(c.source)}">＋ Thêm ${c.provider === "codex" ? "Codex" : "từ Claude Code"}: ${esc(c.email)}</button>`)
    .join("");
  const li = $("login-idle"); if (li) li.hidden = state.logging_in;
  const lb = $("login-busy"); if (lb) lb.hidden = !state.logging_in;
  const le = $("login-error"); if (le) { le.hidden = !state.login_error; le.textContent = state.login_error || ""; }
  const as = $("autostart"); if (as) as.checked = !!state.autostart;
  $("updated").textContent = state.last_update
    ? new Date(state.last_update * 1000).toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit" })
    : "";
}

document.addEventListener("click", async (e) => {
  const t = e.target.closest("button");
  if (!t || t.disabled) return;
  if (t.dataset.claim) {
    const key = t.dataset.claim;
    if (!pendingClaim.has(key)) { pendingClaim.add(key); render(); setTimeout(() => { pendingClaim.delete(key); render(); }, 5000); return; }
    pendingClaim.delete(key);
    const [id, gid] = key.split("|");
    await invoke("claim_gift", { id, grantId: gid === "juniper" ? null : gid });
  } else if (t.dataset.remove) {
    await invoke("remove_account", { id: t.dataset.remove });
  } else if (t.dataset.source) {
    await invoke("add_candidate", { provider: t.dataset.provider, source: t.dataset.source }).catch((m) => alertInline(m));
  } else if (t.classList.contains("chrome-open")) {
    await invoke("open_chrome", { id: t.dataset.acc });
  } else if (t.dataset.install != null) {
    t.textContent = "Đang cập nhật…";
    t.disabled = true;
    await invoke("install_update").catch((m) => alertInline(m));
  } else if (t.id === "check-update") {
    t.textContent = "Đang kiểm tra…";
    await invoke("check_update");
    t.textContent = "Kiểm tra cập nhật";
  }
});

document.addEventListener("change", (e) => {
  const s = e.target.closest("select.chrome-pick");
  if (s) invoke("set_chrome_profile", { id: s.dataset.acc, dir: s.value || null });
});

function alertInline(m) { state.login_error = String(m); render(); }

// ---- Modal Tùy chọn ----
const DEFAULT_SETTINGS = { menubar: "full", alerts: true, json_export: false, refresh_secs: 300, show_remaining: false, shortcut: true, floating: false };
function settingsHtml(s) {
  const sel = (a, b) => (String(a) === String(b) ? " selected" : "");
  const ck = (v) => (v ? " checked" : "");
  const refreshOpts = [[60, "1 phút"], [120, "2 phút"], [300, "5 phút"], [600, "10 phút"]];
  return `<div class="sheet">
    <div class="sheet-head"><b>Tùy chọn</b>
      <button class="icon" id="set-close" aria-label="Đóng"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg></button></div>

    <div class="opt sect"><div class="sect-head">Tài khoản</div>
      <div id="candidates"></div>
      <div id="login-idle"><button id="login" class="link">＋ Đăng nhập tài khoản khác</button></div>
      <div id="login-busy" hidden><div class="row"><span class="spinner"></span> Đã mở trình duyệt. Bấm “Authorize” rồi quay lại. <button id="cancel" class="small">Hủy</button></div></div>
      <p id="login-error" class="error" hidden></p></div>

    <label class="opt"><span>Thanh menu</span>
      <select id="set-menubar" class="sf"><option value="full"${sel(s.menubar, "full")}>Đầy đủ — 45% · 12%</option><option value="compact"${sel(s.menubar, "compact")}>Gọn — C45 X81</option></select></label>
    <label class="opt check"><input type="checkbox" id="set-remaining" class="sf"${ck(s.show_remaining)}><span>Hiện % <b>còn lại</b> thay vì đã dùng</span></label>
    <label class="opt check"><input type="checkbox" id="set-alerts" class="sf"${ck(s.alerts)}><span>Cảnh báo khi chạm 90% / 95% và khi reset</span></label>
    <label class="opt check"><input type="checkbox" id="set-shortcut" class="sf"${ck(s.shortcut)}><span>Phím tắt toàn cục mở popup (<code>⌘⇧U</code>)</span></label>
    <label class="opt check"><input type="checkbox" id="set-float" class="sf"${ck(s.floating)}><span>Cửa sổ nổi mini ở góc màn hình</span></label>
    <label class="opt check"><input type="checkbox" id="set-json" class="sf"${ck(s.json_export)}><span>Xuất trạng thái ra <code>~/.quota-ai/status.json</code> để nhúng status line</span></label>
    <label class="opt"><span>Tự làm mới</span>
      <select id="set-refresh" class="sf">${refreshOpts.map(([v, t]) => `<option value="${v}"${sel(s.refresh_secs, v)}>${t}</option>`).join("")}</select></label>
    <label class="opt check"><input type="checkbox" id="autostart"><span>Mở cùng máy (tự chạy khi đăng nhập macOS)</span></label>

    <div class="opt sect"><div class="sect-head">Lịch sử 30 ngày <span class="muted">(đỉnh % phiên 5 giờ)</span></div>
      <div class="heat" id="heatmap"></div></div>

    <div class="opt"><span class="muted" style="font-size:11.5px">Quota AI 1.0.1 · bencode.vn</span>
      <button class="small" id="check-update">Kiểm tra cập nhật</button></div>
  </div>`;
}
function openSettings() {
  const m = $("settings-modal");
  m.innerHTML = settingsHtml((state && state.settings) || DEFAULT_SETTINGS);
  m.hidden = false;
  $("set-close").onclick = closeSettings;
  m.onclick = (e) => { if (e.target === m) closeSettings(); };
  m.querySelectorAll(".sf").forEach((el) => el.addEventListener("change", saveSettings));
  $("login").onclick = () => invoke("start_login");
  $("cancel").onclick = () => invoke("cancel_login");
  $("autostart").onchange = (e) => invoke("set_autostart", { enabled: e.target.checked });
  render(); // đổ tài khoản + trạng thái đăng nhập + "Mở cùng máy" vào modal
  renderHeatmap();
}
function closeSettings() { $("settings-modal").hidden = true; }
function saveSettings() {
  const settings = {
    menubar: $("set-menubar").value,
    alerts: $("set-alerts").checked,
    json_export: $("set-json").checked,
    refresh_secs: parseInt($("set-refresh").value, 10),
    show_remaining: $("set-remaining").checked,
    shortcut: $("set-shortcut").checked,
    floating: $("set-float").checked,
  };
  invoke("update_settings", { settings });
}

// Heatmap 30 ngày: lấy lịch sử cục bộ rồi vẽ dải ô màu theo đỉnh % mỗi ngày.
async function renderHeatmap() {
  let hist = {};
  try { hist = (await invoke("get_history")) || {}; } catch (_) {}
  const el = $("heatmap");
  if (!el) return;
  const today = new Date();
  const cells = [];
  for (let i = 29; i >= 0; i--) {
    const d = new Date(today);
    d.setDate(today.getDate() - i);
    const key = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
    const v = hist[key];
    const p = v == null ? null : Math.round(v);
    const lv = p == null ? "none" : p >= 90 ? "d3" : p >= 70 ? "d2" : p >= 1 ? "d1" : "d0";
    cells.push(`<i class="hm ${lv}" title="${key}${p == null ? ": chưa có dữ liệu" : `: đỉnh ${p}%`}"></i>`);
  }
  el.innerHTML = cells.join("");
}

$("refresh").onclick = () => invoke("refresh");
$("settings").onclick = openSettings;
$("guide").onclick = () => invoke("open_guide");
$("quit").onclick = () => invoke("quit_app");
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  const m = $("settings-modal");
  if (m && !m.hidden) closeSettings();
  else invoke("hide_popup");
});

listen("state", (e) => { state = e.payload; render(); });
invoke("get_state").then((s) => { state = s; render(); });
