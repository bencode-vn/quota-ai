//! Trạng thái app: danh sách tài khoản, quota từng tài khoản, đăng nhập, nhận quà.
//! Không giữ khóa trong lúc gọi mạng.

use crate::api::{self, ApiError};
use crate::login::{self, Outcome};
use crate::status::{self, Health};
use crate::vault::{self, Account, Provider, Settings};
use crate::{chrome, claude_code, codex};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Mutex;

/// Các mốc % phiên 5 giờ sẽ bắn thông báo (mỗi mốc một lần).
const ALERT_THRESHOLDS: [u8; 2] = [90, 95];

#[derive(Default, Clone, Serialize)]
pub struct Status {
    pub usage: Option<Value>,
    pub error: Option<String>,
    pub message: Option<String>,
    pub claiming: bool,
    /// Unix giây: trước mốc này thì bỏ qua gọi lại (lùi nhịp sau khi gặp 429).
    #[serde(skip)]
    pub retry_after: i64,
    /// Mốc cảnh báo cao nhất đã thông báo cho phiên 5 giờ (để không báo lại cùng mốc).
    #[serde(skip)]
    pub alert_level: u8,
}

/// Phiên đăng nhập (Claude Code hoặc Codex) có trên máy mà app chưa thêm.
#[derive(Clone, Serialize)]
pub struct Candidate {
    pub provider: Provider,
    pub source: String,
    pub email: String,
}

#[derive(Default)]
pub struct Inner {
    pub accounts: Vec<Account>,
    pub status: HashMap<String, Status>,
    /// Phiên có trên máy mà app chưa thêm.
    pub candidates: Vec<Candidate>,
    pub logging_in: bool,
    pub login_error: Option<String>,
    pub last_update: Option<i64>,
    /// Máy chủ localhost đang chờ mã đăng nhập (để hủy khi cần).
    pub pending_login: Option<login::Pending>,
    pub settings: Settings,
    /// Trạng thái outage của Anthropic / OpenAI (cập nhật mỗi lần làm mới).
    pub health_claude: Health,
    pub health_codex: Health,
    /// Phiên bản bản cập nhật mới (nếu có) để hiện nút Cập nhật.
    pub update_version: Option<String>,
}

pub struct Store {
    pub inner: Mutex<Inner>,
}

impl Store {
    pub fn new() -> Self {
        Store {
            inner: Mutex::new(Inner {
                accounts: vault::load_accounts(),
                settings: vault::load_settings(),
                ..Default::default()
            }),
        }
    }
}

fn store(app: &AppHandle) -> &Store {
    app.state::<Store>().inner()
}

// ---------------------------------------------------------------- Ảnh chụp trạng thái cho giao diện

pub async fn snapshot(app: &AppHandle) -> Value {
    // Đọc hồ sơ Chrome trước khi giữ khóa (tránh IO trong lúc giữ lock).
    let chrome_profiles = chrome::profiles();
    let g = store(app).inner.lock().await;
    let accounts: Vec<Value> = g
        .accounts
        .iter()
        .map(|a| {
            let st = g.status.get(&a.id).cloned().unwrap_or_default();
            json!({
                "id": a.id, "email": a.email, "org_name": a.org_name,
                "provider": a.provider,
                "from_claude_code": a.claude_code_source.is_some(),
                "chrome_profile": a.chrome_profile,
                "usage": st.usage, "error": st.error, "message": st.message, "claiming": st.claiming,
            })
        })
        .collect();
    let candidates: Vec<Value> = g.candidates.iter()
        .map(|c| json!({ "provider": c.provider, "source": c.source, "email": c.email }))
        .collect();
    json!({
        "accounts": accounts,
        "candidates": candidates,
        "chrome_profiles": chrome_profiles,
        "logging_in": g.logging_in,
        "login_error": g.login_error,
        "last_update": g.last_update,
        "autostart": app.autolaunch().is_enabled().unwrap_or(false),
        "settings": g.settings,
        "status": { "claude": g.health_claude, "codex": g.health_codex },
        "update_version": g.update_version,
    })
}

/// Ghi phiên bản cập nhật mới (hoặc xóa) rồi cập nhật giao diện.
pub async fn set_update_version(app: &AppHandle, v: Option<String>) {
    store(app).inner.lock().await.update_version = v;
    publish(app).await;
}

/// Gửi trạng thái mới cho giao diện và cập nhật chữ cạnh icon.
pub async fn publish(app: &AppHandle) {
    let snap = snapshot(app).await;
    let compact = snap.pointer("/settings/menubar").and_then(Value::as_str) == Some("compact");
    let mut parts = vec![];
    let mut tip = vec!["Quota AI".to_string()];
    let mut gift = false;
    for a in snap["accounts"].as_array().into_iter().flatten() {
        if let Some(u) = a["usage"].as_object() {
            let p = u.get("session_percent").and_then(Value::as_f64).unwrap_or(0.0).round() as i64;
            let email = a["email"].as_str().unwrap_or("");
            if compact {
                // "C45" / "X81" — chữ cái theo nhà cung cấp, không có dấu %.
                let letter = if a["provider"].as_str() == Some("codex") { "X" } else { "C" };
                parts.push(format!("{letter}{p}"));
            } else {
                parts.push(format!("{p}%"));
            }
            tip.push(format!("{email}: phiên 5 giờ {p}%"));
            gift |= u.get("gifts").and_then(Value::as_array).is_some_and(|g| !g.is_empty())
                || u.get("juniper").and_then(Value::as_bool) == Some(true);
        }
    }
    let sep = if compact { " " } else { " · " };
    let title = parts.join(sep); // không gắn 🎁 lên menu bar; quà vẫn báo trong tooltip + popup
    if let Some(tray) = app.tray_by_id("main") {
        #[cfg(target_os = "macos")]
        let _ = tray.set_title(Some(title.trim()));
        let _ = tray.set_tooltip(Some(if gift { format!("{}\nCó quà reset chờ nhận", tip.join("\n")) } else { tip.join("\n") }));
    }
    if snap.pointer("/settings/json_export").and_then(Value::as_bool) == Some(true) {
        write_status_json(&snap, title.trim());
    }
    let _ = app.emit("state", snap);
}

/// Ghi trạng thái ra ~/.quota-ai/status.json để nhúng vào status line (tmux/Starship/IDE).
fn write_status_json(snap: &Value, menubar: &str) {
    let Some(home) = dirs::home_dir() else { return };
    let dir = home.join(".quota-ai");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let accounts: Vec<Value> = snap["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let u = a["usage"].as_object()?;
            Some(json!({
                "provider": a["provider"],
                "email": a["email"],
                "session_percent": u.get("session_percent").and_then(Value::as_f64).unwrap_or(0.0).round(),
                "rows": u.get("rows"),
            }))
        })
        .collect();
    let out = json!({ "updated": api::now(), "menubar": menubar, "accounts": accounts });
    if let Ok(s) = serde_json::to_string_pretty(&out) {
        let _ = std::fs::write(dir.join("status.json"), s);
    }
}

// ---------------------------------------------------------------- Token

async fn account(app: &AppHandle, id: &str) -> Option<Account> {
    store(app).inner.lock().await.accounts.iter().find(|a| a.id == id).cloned()
}

async fn access_token(app: &AppHandle, id: &str, force: bool) -> Result<String, ApiError> {
    let acc = account(app, id).await.ok_or(ApiError::Unauthorized)?;
    // Tài khoản theo Claude Code: đọc token Claude Code đang giữ, không tự làm mới
    // (làm mới sẽ xoay vòng refresh token và khiến Claude Code bị đăng xuất).
    if let Some(src) = &acc.claude_code_source {
        return match claude_code::read(src) {
            None => Err(ApiError::Other("Không còn phiên Claude Code của tài khoản này trên máy.".into())),
            Some(c) if c.expires_at < api::now() => {
                Err(ApiError::Other("Token Claude Code đã hết hạn. Mở Claude Code một lần để nó tự làm mới.".into()))
            }
            Some(c) => Ok(c.access),
        };
    }
    let mut t = vault::load_tokens(id).ok_or(ApiError::Unauthorized)?;
    if force || t.expires_at - api::now() < 120 {
        t = api::refresh(&t).await?;
        vault::save_tokens(id, &t).map_err(ApiError::Other)?;
    }
    Ok(t.access)
}

async fn with_token<T, F, Fut>(app: &AppHandle, id: &str, f: F) -> Result<T, ApiError>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<T, ApiError>>,
{
    match f(access_token(app, id, false).await?).await {
        // access token bị thu hồi sớm: làm mới một lần rồi thử lại (chỉ với token riêng của app)
        Err(ApiError::Unauthorized) if account(app, id).await.is_some_and(|a| a.claude_code_source.is_none()) => {
            f(access_token(app, id, true).await?).await
        }
        r => r,
    }
}

// ---------------------------------------------------------------- Quota

pub async fn refresh_account(app: &AppHandle, id: &str) {
    let now = api::now();
    // Lùi nhịp: nếu vừa bị giới hạn tần suất (429), bỏ qua lượt này để khỏi dồn thêm.
    if store(app).inner.lock().await.status.get(id).is_some_and(|st| st.retry_after > now) {
        return;
    }
    let acc = account(app, id).await;
    let email = acc.as_ref().map(|a| a.email.clone()).unwrap_or_default();
    let view = match &acc {
        // Codex: đọc token Codex trên máy (chỉ đọc), gọi usage của Codex.
        Some(a) if a.provider == Provider::Codex => match a.codex_source.as_deref().and_then(codex::read) {
            None => Err(ApiError::Other("Không còn phiên Codex trên máy.".into())),
            Some(c) if c.expires_at < api::now() => {
                Err(ApiError::Other("Token Codex đã hết hạn. Mở Codex một lần để nó tự làm mới.".into()))
            }
            Some(c) => codex::usage(&c.access, &c.account_id).await.map(|u| codex::usage_view(&u)),
        },
        // Claude (mặc định).
        _ => with_token(app, id, |t| async move { api::usage(&t).await }).await.map(|u| api::usage_view(&u)),
    };
    // Tin cần báo (nếu có), gửi sau khi nhả khóa.
    let mut notif: Option<String> = None;
    {
        let mut g = store(app).inner.lock().await;
        let alerts_on = g.settings.alerts;
        let st = g.status.entry(id.to_string()).or_default();
        match view {
            Ok(v) => {
                if alerts_on {
                    let p = v.get("session_percent").and_then(Value::as_f64).unwrap_or(0.0).round() as u8;
                    let crossed = ALERT_THRESHOLDS.iter().rev().find(|&&t| p >= t).copied().unwrap_or(0);
                    if crossed > st.alert_level {
                        // Vượt một mốc mới (90% hoặc 95%): báo một lần.
                        notif = Some(format!("{email}: phiên 5 giờ đã dùng {p}%"));
                        st.alert_level = crossed;
                    } else if st.alert_level > 0 && p < 10 {
                        // Chu kỳ vừa reset về gần 0: báo rồi xóa mức.
                        notif = Some(format!("{email}: phiên 5 giờ đã reset về {p}%"));
                        st.alert_level = 0;
                    }
                }
                st.usage = Some(v);
                st.error = None;
                st.retry_after = 0;
            }
            Err(e) => {
                // 429: lùi nhịp 90 giây trước khi thử lại (chống dồn khi bấm Làm mới liên tục / khởi động lại).
                if matches!(e, ApiError::Http(429, _)) {
                    st.retry_after = now + 90;
                }
                st.error = Some(e.to_string());
            }
        }
    }
    if let Some(body) = notif {
        let _ = app.notification().builder().title("Quota AI").body(body).show();
    }
}

pub async fn refresh_all(app: &AppHandle) {
    let ids: Vec<String> = store(app).inner.lock().await.accounts.iter().map(|a| a.id.clone()).collect();
    for id in ids {
        refresh_account(app, &id).await;
    }
    scan_sessions(app).await;
    // Trạng thái outage (độc lập với API quota nên không ảnh hưởng 429).
    let hc = status::anthropic().await;
    let ho = status::openai().await;
    // Ghi đỉnh % phiên 5 giờ hôm nay cho heatmap.
    let date = today_local();
    {
        let mut g = store(app).inner.lock().await;
        g.health_claude = hc;
        g.health_codex = ho;
        g.last_update = Some(api::now());
        if !date.is_empty() {
            let peak = g.status.values()
                .filter_map(|s| s.usage.as_ref())
                .filter_map(|u| u.get("session_percent").and_then(Value::as_f64))
                .fold(0.0_f64, f64::max);
            drop(g);
            vault::record_peak(&date, peak);
        }
    }
    publish(app).await;
}

/// Ngày local dạng YYYY-MM-DD (dùng lệnh `date`); rỗng nếu không lấy được (bỏ ghi heatmap).
fn today_local() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| s.len() == 10)
        .unwrap_or_default()
}

/// Tìm phiên Claude Code và Codex trên máy mà app chưa có.
pub async fn scan_sessions(app: &AppHandle) {
    let now = api::now();
    // Lấy một lần: id đã biết + nguồn đã thêm vào tài khoản (để không gọi lại API cho nguồn đã dùng).
    let (known, adopted): (Vec<String>, Vec<String>) = {
        let g = store(app).inner.lock().await;
        let known = g.accounts.iter().map(|a| a.id.clone()).collect();
        let adopted = g.accounts.iter()
            .filter_map(|a| a.claude_code_source.clone().or_else(|| a.codex_source.clone()))
            .collect();
        (known, adopted)
    };
    let mut found: Vec<Candidate> = vec![];
    // Trùng xét theo (provider, email): cùng email ở Claude và Codex là hai tài khoản khác nhau.
    let dup = |found: &[Candidate], provider: Provider, email: &str| {
        found.iter().any(|c| c.provider == provider && c.email == email)
    };
    // Claude Code — bỏ qua nguồn đã thêm làm tài khoản.
    for c in claude_code::all().into_iter().filter(|c| c.expires_at > now && !adopted.contains(&c.source)) {
        if let Ok(p) = api::profile(&c.access).await {
            if !known.contains(&p.id) && !dup(&found, Provider::Claude, &p.email) {
                found.push(Candidate { provider: Provider::Claude, source: c.source, email: p.email });
            }
        }
    }
    // Codex — bỏ qua nguồn đã thêm làm tài khoản.
    for c in codex::all().into_iter().filter(|c| c.expires_at > now && !adopted.contains(&c.source)) {
        if let Ok(u) = codex::usage(&c.access, &c.account_id).await {
            let id = codex::account_key(&u);
            let email = u["email"].as_str().unwrap_or_default().to_string();
            if !known.contains(&id) && !dup(&found, Provider::Codex, &email) {
                found.push(Candidate { provider: Provider::Codex, source: c.source, email });
            }
        }
    }
    store(app).inner.lock().await.candidates = found;
}

fn upsert(g: &mut Inner, acc: Account) {
    match g.accounts.iter_mut().find(|a| a.id == acc.id) {
        Some(a) => *a = acc,
        None => g.accounts.push(acc),
    }
    vault::save_accounts(&g.accounts);
}

pub async fn add_candidate(app: &AppHandle, provider: &str, source: &str) -> Result<(), String> {
    let id = if provider == "codex" {
        add_from_codex(app, source).await?
    } else {
        add_from_claude_code(app, source).await?
    };
    {
        let mut g = store(app).inner.lock().await;
        g.candidates.retain(|c| c.source != source);
    }
    refresh_account(app, &id).await;
    publish(app).await;
    Ok(())
}

async fn add_from_claude_code(app: &AppHandle, source: &str) -> Result<String, String> {
    let c = claude_code::read(source).ok_or("Không đọc được phiên Claude Code này.")?;
    let p = api::profile(&c.access).await.map_err(|e| e.to_string())?;
    let mut g = store(app).inner.lock().await;
    upsert(&mut g, Account {
        id: p.id.clone(), email: p.email, org_name: p.org_name, org_uuid: p.org_uuid,
        claude_code_source: Some(source.to_string()), provider: Provider::Claude, codex_source: None,
        chrome_profile: None,
    });
    Ok(p.id)
}

async fn add_from_codex(app: &AppHandle, source: &str) -> Result<String, String> {
    let c = codex::read(source).ok_or("Không đọc được phiên Codex này.")?;
    let u = codex::usage(&c.access, &c.account_id).await.map_err(|e| e.to_string())?;
    let id = codex::account_key(&u);
    let email = u["email"].as_str().unwrap_or_default().to_string();
    let mut g = store(app).inner.lock().await;
    upsert(&mut g, Account {
        id: id.clone(), email, org_name: codex::plan_label(&u), org_uuid: c.account_id,
        claude_code_source: None, provider: Provider::Codex, codex_source: Some(source.to_string()),
        chrome_profile: None,
    });
    Ok(id)
}

pub async fn remove(app: &AppHandle, id: &str) {
    {
        let mut g = store(app).inner.lock().await;
        g.accounts.retain(|a| a.id != id);
        g.status.remove(id);
        vault::save_accounts(&g.accounts);
    }
    vault::delete_tokens(id);
    scan_sessions(app).await;
    publish(app).await;
}

// ---------------------------------------------------------------- Đăng nhập

pub async fn start_login(app: &AppHandle) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    // Dựng máy chủ localhost trước để biết cổng, rồi mới mở trình duyệt với redirect đúng cổng.
    let pending = match login::start_server(tx) {
        Ok(p) => p,
        Err(e) => {
            let mut g = store(app).inner.lock().await;
            g.login_error = Some(format!("Không mở được cổng localhost: {e}"));
            drop(g);
            publish(app).await;
            return;
        }
    };
    let redirect = api::redirect_uri(pending.port);
    let pkce = api::Pkce::new();
    let url = api::authorize_url(&pkce, &redirect).to_string();
    {
        let mut g = store(app).inner.lock().await;
        g.logging_in = true;
        g.login_error = None;
        g.pending_login = Some(pending);
    }
    publish(app).await;
    if let Err(e) = login::open_in_browser(&url) {
        let mut g = store(app).inner.lock().await;
        g.logging_in = false;
        g.login_error = Some(format!("Không mở được trình duyệt: {e}"));
        g.pending_login = None;
        drop(g);
        publish(app).await;
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match rx.recv().await.unwrap_or(Outcome::Cancelled) {
            Outcome::Code { code, state } => finish_login(&app, &code, state, &pkce, &redirect).await,
            Outcome::Failed(m) => Err(format!("Claude từ chối đăng nhập: {m}")),
            Outcome::Cancelled => Ok(()),
        };
        {
            let mut g = store(&app).inner.lock().await;
            g.logging_in = false;
            g.pending_login = None;
            if let Err(e) = result {
                g.login_error = Some(e);
            }
        }
        publish(&app).await;
    });
}

async fn finish_login(app: &AppHandle, code: &str, state: Option<String>, pkce: &api::Pkce, redirect: &str) -> Result<(), String> {
    // Bắt buộc có và khớp `state` (chống CSRF): callback thiếu state cũng bị từ chối.
    if state.as_deref() != Some(pkce.state.as_str()) {
        return Err("Mã đăng nhập không khớp phiên.".into());
    }
    let code = code.split('#').next().unwrap_or(code);
    let t = api::exchange(code, pkce, redirect).await.map_err(|e| format!("Đổi mã đăng nhập thất bại: {e}"))?;
    let p = api::profile(&t.access).await.map_err(|e| e.to_string())?;
    vault::save_tokens(&p.id, &t)?;
    {
        let mut g = store(app).inner.lock().await;
        let email = p.email.clone();
        upsert(&mut g, Account {
            id: p.id.clone(), email: p.email, org_name: p.org_name, org_uuid: p.org_uuid,
            claude_code_source: None, provider: Provider::Claude, codex_source: None,
            chrome_profile: None,
        });
        g.candidates.retain(|c| c.email != email);
    }
    refresh_account(app, &p.id).await;
    Ok(())
}

pub async fn cancel_login(app: &AppHandle) {
    let mut g = store(app).inner.lock().await;
    if let Some(p) = g.pending_login.take() {
        p.cancel();
    }
    g.logging_in = false;
    drop(g);
    publish(app).await;
}

// ---------------------------------------------------------------- Hồ sơ Chrome (đổi tài khoản Claude-in-Chrome)

/// Gán (hoặc bỏ) hồ sơ Chrome cho một tài khoản.
pub async fn set_chrome_profile(app: &AppHandle, id: &str, dir: Option<String>) {
    {
        let mut g = store(app).inner.lock().await;
        if let Some(a) = g.accounts.iter_mut().find(|a| a.id == id) {
            a.chrome_profile = dir.filter(|s| !s.is_empty());
        }
        vault::save_accounts(&g.accounts);
    }
    publish(app).await;
}

/// Mở Chrome ở hồ sơ đã gán cho tài khoản này.
pub async fn open_chrome(app: &AppHandle, id: &str) {
    let dir = account(app, id).await.and_then(|a| a.chrome_profile);
    let msg = match dir {
        None => "Chưa chọn hồ sơ Chrome cho tài khoản này.".to_string(),
        Some(d) => match chrome::open_profile(&d) {
            Ok(()) => "Đã mở Chrome. Trong Claude Code: /login tài khoản này rồi /chrome để kết nối.".to_string(),
            Err(e) => e,
        },
    };
    {
        let mut g = store(app).inner.lock().await;
        g.status.entry(id.to_string()).or_default().message = Some(msg);
    }
    publish(app).await;
}

// ---------------------------------------------------------------- Thiết lập

/// Lưu thiết lập mới (từ modal tùy chọn) rồi cập nhật giao diện + tiêu đề menu bar.
pub async fn update_settings(app: &AppHandle, s: Settings) {
    {
        let mut g = store(app).inner.lock().await;
        g.settings = s;
        vault::save_settings(&g.settings);
    }
    publish(app).await;
}

/// Chu kỳ làm mới hiện tại (giây), kẹp trong [30, 3600].
pub async fn refresh_interval_secs(app: &AppHandle) -> u64 {
    store(app).inner.lock().await.settings.refresh_secs.clamp(30, 3600)
}

/// Bản sao thiết lập hiện tại (để áp dụng phím tắt / cửa sổ nổi lúc khởi động).
pub async fn get_settings(app: &AppHandle) -> Settings {
    store(app).inner.lock().await.settings.clone()
}

// ---------------------------------------------------------------- Nhận quà

pub async fn claim(app: &AppHandle, id: &str, grant_id: Option<String>) {
    let Some(acc) = account(app, id).await else { return };
    {
        let mut g = store(app).inner.lock().await;
        let st = g.status.entry(id.to_string()).or_default();
        st.claiming = true;
        st.message = None;
    }
    publish(app).await;
    let program = if grant_id.is_some() { "cedar_ember" } else { "juniper_tide" };
    let r = with_token(app, id, |t| {
        let org = acc.org_uuid.clone();
        let g = grant_id.clone();
        async move { api::claim(&t, &org, program, g.as_deref()).await }
    })
    .await;
    {
        let mut g = store(app).inner.lock().await;
        let st = g.status.entry(id.to_string()).or_default();
        st.claiming = false;
        st.message = Some(match r {
            Ok(v) => api::describe_claim(&v),
            Err(e) => format!("Không nhận được: {e}"),
        });
    }
    refresh_account(app, id).await;
    publish(app).await;
}
