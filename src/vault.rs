//! Lưu trữ tài khoản.
//! - Danh sách tài khoản (không có bí mật): file JSON trong thư mục dữ liệu app.
//! - Token: kho bí mật của hệ điều hành (Keychain trên macOS, Credential Manager trên Windows),
//!   mỗi tài khoản một mục, vì Credential Manager giới hạn khoảng 2,5 KB mỗi mục.

use crate::api::Tokens;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;

const SERVICE: &str = "ClaudeQuota";

/// Nhà cung cấp quota của một tài khoản.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Claude,
    /// Codex (ChatGPT của OpenAI).
    Codex,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Account {
    pub id: String,
    pub email: String,
    pub org_name: String,
    pub org_uuid: String,
    /// Có giá trị nếu tài khoản lấy theo phiên Claude Code: app chỉ đọc token của Claude Code, không tự làm mới.
    pub claude_code_source: Option<String>,
    /// Claude (mặc định) hay Codex. Trường mới: file tài khoản cũ không có → mặc định Claude.
    #[serde(default)]
    pub provider: Provider,
    /// Có giá trị nếu tài khoản lấy theo phiên Codex trên máy (~/.codex/auth.json): app chỉ đọc, không tự làm mới.
    #[serde(default)]
    pub codex_source: Option<String>,
    /// Hồ sơ Chrome (thư mục profile, vd "Default", "Profile 10") đã đăng nhập claude.ai cho tài khoản này,
    /// để mở nhanh khi cần đổi tài khoản Claude-in-Chrome. Chỉ dùng cho tài khoản Claude.
    #[serde(default)]
    pub chrome_profile: Option<String>,
}

/// Chế độ hiển thị trên thanh menu.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum MenubarMode {
    /// "45% · 12%" — đầy đủ %.
    #[default]
    Full,
    /// "C45 X81" — siêu gọn cho máy có tai thỏ.
    Compact,
}

/// Thiết lập người dùng (không có bí mật): lưu cạnh accounts.json.
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    pub menubar: MenubarMode,
    /// Bật thông báo macOS khi chạm ngưỡng cao / vừa reset.
    pub alerts: bool,
    /// Ghi trạng thái ra ~/.quota-ai/status.json để nhúng status line (tmux/Starship/IDE).
    pub json_export: bool,
    /// Chu kỳ tự làm mới (giây).
    pub refresh_secs: u64,
    /// Hiện % CÒN LẠI thay vì % đã dùng.
    pub show_remaining: bool,
    /// Bật phím tắt toàn cục (⌘⇧U) mở popup.
    pub shortcut: bool,
    /// Hiện cửa sổ nổi mini ở góc màn hình.
    pub floating: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            menubar: MenubarMode::Full,
            alerts: true,
            json_export: false,
            refresh_secs: 300,
            show_remaining: false,
            shortcut: true,
            floating: false,
        }
    }
}

fn data_dir() -> PathBuf {
    let base = dirs::data_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("vn.bencode.quotaai");
    let _ = std::fs::create_dir_all(&dir);
    // Di cư một lần từ tên thư mục cũ của các bản trước, giữ tài khoản/thiết lập/lịch sử.
    let old = base.join("vn.genco1.claudequota");
    if old.is_dir() && !dir.join("accounts.json").exists() {
        for f in ["accounts.json", "settings.json", "history.json"] {
            let _ = std::fs::copy(old.join(f), dir.join(f));
        }
    }
    dir
}

fn accounts_file() -> PathBuf {
    data_dir().join("accounts.json")
}

fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    if let Ok(j) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(settings_file(), j);
    }
}

// ---- Lịch sử dùng theo ngày (heatmap): { "YYYY-MM-DD": đỉnh % phiên 5 giờ } ----

fn history_file() -> PathBuf {
    data_dir().join("history.json")
}

pub fn load_history() -> Map<String, Value> {
    std::fs::read_to_string(history_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Ghi đỉnh % của một ngày (chỉ tăng, không giảm) và dọn mục cũ hơn ~400 ngày.
pub fn record_peak(date: &str, pct: f64) {
    let mut h = load_history();
    let cur = h.get(date).and_then(Value::as_f64).unwrap_or(0.0);
    if pct <= cur && h.contains_key(date) {
        return; // không có gì mới
    }
    h.insert(date.to_string(), serde_json::json!(pct.max(cur).round()));
    // Giữ gọn: bỏ bớt nếu quá nhiều ngày.
    if h.len() > 420 {
        let mut keys: Vec<String> = h.keys().cloned().collect();
        keys.sort();
        for k in keys.iter().take(h.len() - 400) {
            h.remove(k);
        }
    }
    if let Ok(j) = serde_json::to_string(&h) {
        let _ = std::fs::write(history_file(), j);
    }
}

pub fn load_accounts() -> Vec<Account> {
    std::fs::read_to_string(accounts_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_accounts(accounts: &[Account]) {
    if let Ok(s) = serde_json::to_string_pretty(accounts) {
        let _ = std::fs::write(accounts_file(), s);
    }
}

fn entry(id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).ok()
}

pub fn load_tokens(id: &str) -> Option<Tokens> {
    serde_json::from_str(&entry(id)?.get_password().ok()?).ok()
}

pub fn save_tokens(id: &str, t: &Tokens) -> Result<(), String> {
    let e = entry(id).ok_or("Không mở được kho bí mật của hệ điều hành")?;
    e.set_password(&serde_json::to_string(t).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Không lưu được token: {e}"))
}

pub fn delete_tokens(id: &str) {
    if let Some(e) = entry(id) {
        let _ = e.delete_credential();
    }
}
