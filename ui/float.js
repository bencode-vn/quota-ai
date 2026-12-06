// Cửa sổ nổi mini (frosted): mỗi tài khoản một vòng gradient % phiên 5 giờ + tên + Tuần %.
const { listen } = window.__TAURI__.event;
const { invoke } = window.__TAURI__.core;
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const GRAD = { claude: ["var(--c1)", "var(--c2)"], codex: ["var(--x1)", "var(--x2)"], warn: ["var(--w1)", "var(--w2)"], danger: ["var(--d1)", "var(--d2)"] };
const GLOW = { claude: "rgba(201,90,55,.55)", codex: "rgba(31,180,150,.5)", warn: "rgba(199,133,26,.5)", danger: "rgba(210,59,44,.55)" };
const DOT = { claude: "#d2694a", codex: "#1fb496" };
let seq = 0;

function cell(acc, i) {
  const u = acc.usage;
  if (!u) return "";
  const p = Math.round(u.session_percent || 0);
  const w = Math.min(p, 100);
  const prov = acc.provider === "codex" ? "codex" : "claude";
  const k = p >= 90 ? "danger" : p >= 70 ? "warn" : prov;
  const id = "fg" + seq++;
  const name = (acc.email || "").split("@")[0].slice(0, 10);
  const rows = Array.isArray(u.rows) ? u.rows : [];
  const wkRow = rows.find((r) => r.title === "Tuần");
  const wk = wkRow ? Math.round(wkRow.percent || 0) : null;
  return `<div class="cell" style="--i:${i || 0}">
    <div class="ringwrap" style="width:60px;height:60px">
      <svg class="ring" width="60" height="60" viewBox="0 0 44 44"><defs><linearGradient id="${id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${GRAD[k][0]}"/><stop offset="1" stop-color="${GRAD[k][1]}"/></linearGradient></defs>
        <circle class="track" cx="22" cy="22" r="20" pathLength="100"/>
        <circle class="arc" cx="22" cy="22" r="20" pathLength="100" stroke="url(#${id})" style="stroke-dashoffset:${100 - w};filter:drop-shadow(0 0 3px ${GLOW[k]})"/>
      </svg>
      <div class="num"><b class="fval" data-to="${p}">${p}</b><small>%</small></div>
    </div>
    <div class="cap"><span class="pdot" style="background:${DOT[prov]}"></span>${esc(name)}</div>
    ${wk == null ? "" : `<div class="wk">Tuần ${wk}%</div>`}
  </div>`;
}

function animateNumbers() {
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  document.querySelectorAll(".fval").forEach((el, i) => {
    const to = parseInt(el.dataset.to || "0", 10);
    if (reduce || !to) { el.textContent = to; return; }
    el.textContent = "0";
    const dur = 850, start = performance.now() + Math.min(i, 4) * 70;
    function step(t) {
      if (t < start) return requestAnimationFrame(step);
      const k = Math.min(1, (t - start) / dur);
      el.textContent = Math.round(to * (1 - Math.pow(1 - k, 3)));
      if (k < 1) requestAnimationFrame(step);
    }
    requestAnimationFrame(step);
  });
}

function render(s) {
  const el = document.getElementById("f");
  const accs = ((s && s.accounts) || []).filter((a) => a.usage);
  el.innerHTML = accs.length ? accs.map((a, i) => cell(a, i)).join("") : `<div class="fmsg">Quota AI</div>`;
  animateNumbers();
}

listen("state", (e) => render(e.payload));
invoke("get_state").then(render);
