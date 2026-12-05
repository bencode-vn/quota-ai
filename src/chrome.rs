//! Liệt kê hồ sơ (profile) Google Chrome và mở nhanh một hồ sơ cụ thể.
//! Dùng để đổi tài khoản Claude-in-Chrome: mỗi hồ sơ Chrome đã đăng nhập sẵn một tài khoản claude.ai,
//! mở đúng hồ sơ là đổi tài khoản mà extension dùng. Phần `/login` + `/chrome` trong CLI vẫn làm tay.

use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Serialize)]
pub struct Profile {
    /// Thư mục hồ sơ, vd "Default", "Profile 10" — dùng cho cờ --profile-directory.
    pub dir: String,
    /// Tên hiển thị của hồ sơ.
    pub name: String,
    /// Email Google gắn với hồ sơ (nếu có), để anh nhận ra.
    pub email: String,
}

/// Thư mục dữ liệu người dùng của Chrome theo hệ điều hành.
fn chrome_user_data() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        Some(dirs::home_dir()?.join("Library/Application Support/Google/Chrome"))
    }
    #[cfg(target_os = "windows")]
    {
        Some(dirs::data_local_dir()?.join("Google/Chrome/User Data"))
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        Some(dirs::config_dir()?.join("google-chrome"))
    }
}

/// Danh sách hồ sơ Chrome, đọc từ "Local State" (info_cache). Rỗng nếu chưa cài Chrome.
pub fn profiles() -> Vec<Profile> {
    let Some(ls) = chrome_user_data().map(|d| d.join("Local State")) else { return vec![] };
    let Ok(raw) = std::fs::read_to_string(&ls) else { return vec![] };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else { return vec![] };
    let Some(cache) = v.pointer("/profile/info_cache").and_then(Value::as_object) else { return vec![] };
    let mut out: Vec<Profile> = cache
        .iter()
        .map(|(dir, info)| Profile {
            dir: dir.clone(),
            name: info.get("name").and_then(Value::as_str).unwrap_or(dir).to_string(),
            email: info.get("user_name").and_then(Value::as_str).unwrap_or_default().to_string(),
        })
        .collect();
    // Default trước, rồi theo số thứ tự hồ sơ.
    out.sort_by_key(|p| {
        if p.dir == "Default" {
            (0, 0)
        } else {
            (1, p.dir.trim_start_matches("Profile ").parse::<u32>().unwrap_or(u32::MAX))
        }
    });
    out
}

/// Mở Chrome ở một hồ sơ cụ thể.
pub fn open_profile(dir: &str) -> Result<(), String> {
    // Chỉ cho phép tên hồ sơ an toàn (Chrome đặt dạng "Default", "Profile 10", "Guest Profile").
    // Chặn ký tự có thể chèn lệnh nếu accounts.json bị sửa tay (nhất là qua `cmd` trên Windows).
    if dir.is_empty() || !dir.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-')) {
        return Err("Tên hồ sơ Chrome không hợp lệ.".into());
    }
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được Chrome: {e}"))
    };
    let flag = format!("--profile-directory={dir}");
    #[cfg(target_os = "macos")]
    {
        run("open", &["-na", "Google Chrome", "--args", &flag])
    }
    #[cfg(target_os = "windows")]
    {
        run("cmd", &["/C", "start", "", "chrome", &flag])
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        run("google-chrome", &[&flag])
    }
}
