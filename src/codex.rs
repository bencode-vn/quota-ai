//! Đọc (chỉ đọc) phiên đăng nhập Codex (ChatGPT của OpenAI) trên máy và lấy quota.
//! - Nguồn: `~/.codex/auth.json` (hoặc `$CODEX_HOME/auth.json`). Codex CLI tự làm mới token và
//!   ghi lại file này, nên app chỉ ĐỌC, không tự refresh (giống cách xử lý phiên Claude Code).
//! - Quota: `GET chatgpt.com/backend-api/codex/usage` kèm header `chatgpt-account-id`.
//!   Endpoint nội bộ của Codex CLI (không công bố, có thể đổi).
//!
//! Codex KHÔNG có thao tác "nhận quà" thủ công: `rate_limit_reset_credits` chỉ là số lượt reset
//! giới hạn mà backend tự áp dụng khi chạm ngưỡng — app chỉ hiển thị, không có nút nhận.

use crate::api::{self, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use std::path::PathBuf;

const USAGE_URL: &str = "https://chatgpt.com/backend-api/codex/usage";
/// User-Agent của Codex CLI (để backend trả đúng khối quota), ghi đè UA mặc định của client dùng chung.
const USER_AGENT: &str = "codex_cli_rs";

pub struct Credential {
    pub source: String,
    pub access: String,
    pub account_id: String,
    /// Unix giây, giải mã từ trường `exp` của JWT access token.
    pub expires_at: i64,
}

fn auth_files() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(d) = std::env::var("CODEX_HOME") {
        v.push(PathBuf::from(d).join("auth.json"));
    }
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".codex").join("auth.json"));
    }
    // Lọc file có thật và bỏ đường dẫn trùng (CODEX_HOME trỏ đúng ~/.codex).
    let mut seen = std::collections::HashSet::new();
    v.into_iter()
        .filter(|p| p.is_file())
        .filter(|p| seen.insert(std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())))
        .collect()
}

/// Hạn dùng của JWT (trường `exp`); không đọc được thì coi như còn hạn ngắn để vẫn thử gọi.
fn jwt_exp(token: &str) -> i64 {
    token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["exp"].as_i64())
        .unwrap_or_else(|| api::now() + 3600)
}

fn parse(source: String, raw: &str) -> Option<Credential> {
    let v: Value = serde_json::from_str(raw.trim()).ok()?;
    let t = v.get("tokens")?;
    let access = t.get("access_token")?.as_str()?.to_string();
    let account_id = t.get("account_id").and_then(Value::as_str).unwrap_or_default().to_string();
    let expires_at = jwt_exp(&access);
    Some(Credential { source, access, account_id, expires_at })
}

/// Mọi nguồn có thể chứa phiên Codex (chưa đọc nội dung).
pub fn sources() -> Vec<String> {
    auth_files().into_iter().map(|p| format!("file:{}", p.display())).collect()
}

/// Thông tin đăng nhập Codex của một nguồn; None nếu nguồn đó không hợp lệ.
pub fn read(source: &str) -> Option<Credential> {
    let path = source.strip_prefix("file:")?;
    parse(source.to_string(), &std::fs::read_to_string(path).ok()?)
}

pub fn all() -> Vec<Credential> {
    sources().iter().filter_map(|s| read(s)).collect()
}

pub async fn usage(access: &str, account_id: &str) -> Result<Value> {
    api::send(
        api::client()
            .get(USAGE_URL)
            .header("user-agent", USER_AGENT)
            .bearer_auth(access)
            .header("chatgpt-account-id", account_id),
    )
    .await
}

/// Mã tài khoản dùng làm id trong app (khác không gian với uuid của Claude).
/// Lấy từ `account_id` của phiên (đọc từ auth.json) — luôn có, thay vì dựa vào trường
/// trong phản hồi usage (có thể thiếu, sẽ khiến nhiều tài khoản Codex trùng id "codex:").
pub fn account_key(account_id: &str) -> String {
    format!("codex:{account_id}")
}

/// Nhãn gói hiển thị, vd "ChatGPT Plus".
pub fn plan_label(u: &Value) -> String {
    match u["plan_type"].as_str().unwrap_or("") {
        "" => "Codex".into(),
        p => format!("ChatGPT {}", title_case(p)),
    }
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

/// Rút gọn phản hồi usage của Codex thành cùng khuôn dữ liệu giao diện dùng cho Claude.
/// `resets_at` để dạng số (unix giây) — giao diện đã xử lý cả chuỗi ISO lẫn số.
pub fn usage_view(u: &Value) -> Value {
    let rl = &u["rate_limit"];
    let mut rows = vec![];
    for (key, title, default_win) in [("primary_window", "Phiên 5 giờ", 18000), ("secondary_window", "Tuần", 604800)] {
        let w = &rl[key];
        if w.is_object() {
            rows.push(json!({
                "title": title,
                "percent": w["used_percent"].as_f64().unwrap_or(0.0),
                "resets_at": w["reset_at"].as_i64(),
                "window_secs": w["limit_window_seconds"].as_i64().unwrap_or(default_win),
            }));
        }
    }
    // Lượt reset giới hạn miễn phí: backend tự áp dụng khi chạm ngưỡng, không bấm nhận.
    let credits = u["rate_limit_reset_credits"]["available_count"].as_i64().unwrap_or(0);
    let note = (credits > 0).then(|| format!("🎟️ Còn {credits} lượt reset giới hạn tự động"));
    json!({
        "rows": rows,
        "gifts": [],
        "juniper": false,
        "note": note,
        "plan": plan_label(u),
        "session_percent": rows.first().and_then(|r| r["percent"].as_f64()).unwrap_or(0.0),
    })
}
