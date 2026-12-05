//! Đọc (chỉ đọc) các phiên đăng nhập Claude Code có sẵn trên máy.
//! - macOS: Keychain, mục "Claude Code-credentials[-<hash>]", đọc qua /usr/bin/security
//!   (mục đó cấp quyền cho công cụ này nên không bật hộp thoại xin quyền).
//! - Mọi hệ điều hành: file `.credentials.json` trong thư mục cấu hình Claude Code
//!   (Windows và Linux lưu token ở đây).
//!
//! Nguồn được mã hóa thành chuỗi: "keychain:<tên mục>" hoặc "file:<đường dẫn>".

use serde_json::Value;
use std::path::PathBuf;

pub struct Credential {
    pub source: String,
    pub access: String,
    /// Unix giây
    pub expires_at: i64,
}

fn parse(source: String, raw: &str) -> Option<Credential> {
    let v: Value = serde_json::from_str(raw.trim()).ok()?;
    let o = v.get("claudeAiOauth")?;
    let access = o.get("accessToken")?.as_str()?.to_string();
    let ms = o.get("expiresAt").and_then(Value::as_f64).unwrap_or(0.0);
    Some(Credential { source, access, expires_at: (ms / 1000.0) as i64 })
}

fn credential_files() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(d) = std::env::var("CLAUDE_CONFIG_DIR") {
        v.push(PathBuf::from(d).join(".credentials.json"));
    }
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".claude").join(".credentials.json"));
    }
    v.into_iter().filter(|p| p.is_file()).collect()
}

#[cfg(target_os = "macos")]
fn security(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/security").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn keychain_services() -> Vec<String> {
    let Some(dump) = security(&["dump-keychain"]) else { return vec![] };
    let mut v: Vec<String> = dump
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"svce\"<blob>=\""))
        .filter_map(|l| l.strip_suffix('"'))
        .filter(|s| s.starts_with("Claude Code-credentials"))
        .map(String::from)
        .collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(not(target_os = "macos"))]
fn keychain_services() -> Vec<String> {
    vec![]
}

/// Mọi nguồn có thể chứa phiên Claude Code (chưa đọc nội dung).
pub fn sources() -> Vec<String> {
    let mut v: Vec<String> = keychain_services().into_iter().map(|s| format!("keychain:{s}")).collect();
    v.extend(credential_files().into_iter().map(|p| format!("file:{}", p.display())));
    v
}

/// Token claude.ai của một nguồn; None nếu nguồn đó không chứa phiên claude.ai.
pub fn read(source: &str) -> Option<Credential> {
    if let Some(path) = source.strip_prefix("file:") {
        return parse(source.to_string(), &std::fs::read_to_string(path).ok()?);
    }
    #[cfg(target_os = "macos")]
    if let Some(svc) = source.strip_prefix("keychain:") {
        return parse(source.to_string(), &security(&["find-generic-password", "-s", svc, "-w"])?);
    }
    None
}

pub fn all() -> Vec<Credential> {
    sources().iter().filter_map(|s| read(s)).collect()
}
