// Ẩn cửa sổ console khi chạy bản release trên Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod chrome;
mod claude_code;
mod codex;
mod login;
mod selftest;
mod status;
mod store;
mod vault;

use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_positioner::{Position, WindowExt};
use tauri_plugin_updater::UpdaterExt;

const POPUP: &str = "popup";

/// Phím tắt toàn cục mở popup: ⌘⇧U (Ctrl⇧U trên Windows).
fn popup_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyU)
}

/// Bật/tắt phím tắt toàn cục.
fn apply_shortcut(app: &AppHandle, enabled: bool) {
    let gs = app.global_shortcut();
    let sc = popup_shortcut();
    let _ = gs.unregister(sc.clone());
    if enabled {
        let _ = gs.register(sc);
    }
}

/// Bật/tắt cửa sổ nổi mini (góc trên phải màn hình).
fn apply_floating(app: &AppHandle, enabled: bool) {
    if enabled {
        if app.get_webview_window("float").is_some() {
            return;
        }
        // Đặt ở góc trên phải theo kích thước màn hình (logic px).
        let x = app
            .get_webview_window(POPUP)
            .and_then(|w| w.primary_monitor().ok().flatten())
            .map(|m| (m.size().width as f64 / m.scale_factor()) - 266.0)
            .filter(|v| *v > 0.0)
            .unwrap_or(60.0);
        let _ = WebviewWindowBuilder::new(app, "float", WebviewUrl::App("float.html".into()))
            .title("Quota AI")
            .inner_size(250.0, 120.0)
            .position(x, 48.0)
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .build();
    } else if let Some(w) = app.get_webview_window("float") {
        let _ = w.close();
    }
}
/// Lúc popup vừa bị ẩn (ms). Bấm icon ngay sau khi popup mất focus thì coi như muốn đóng, không mở lại.
static LAST_HIDE: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn toggle_popup(app: &AppHandle) {
    let Some(w) = app.get_webview_window(POPUP) else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    if now_ms().saturating_sub(LAST_HIDE.load(Ordering::Relaxed)) < 300 {
        return;
    }
    // macOS: menubar ở trên → popup xổ xuống dưới icon. Windows: khay ở dưới → popup nằm trên icon.
    let pos = if cfg!(target_os = "macos") { Position::TrayCenter } else { Position::TrayBottomCenter };
    let _ = w.move_window(pos);
    let _ = w.show();
    let _ = w.set_focus();
    let app = app.clone();
    tauri::async_runtime::spawn(async move { store::publish(&app).await });
}

// ---------------------------------------------------------------- Lệnh cho giao diện

#[tauri::command]
async fn get_state(app: AppHandle) -> Value {
    store::snapshot(&app).await
}

#[tauri::command]
async fn refresh(app: AppHandle) {
    store::refresh_all(&app).await;
}

#[tauri::command]
async fn start_login(app: AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.hide();
    }
    store::start_login(&app).await;
}

#[tauri::command]
async fn cancel_login(app: AppHandle) {
    store::cancel_login(&app).await;
}

#[tauri::command]
async fn add_candidate(app: AppHandle, provider: String, source: String) -> Result<(), String> {
    store::add_candidate(&app, &provider, &source).await
}

#[tauri::command]
async fn remove_account(app: AppHandle, id: String) {
    store::remove(&app, &id).await;
}

#[tauri::command]
async fn set_chrome_profile(app: AppHandle, id: String, dir: Option<String>) {
    store::set_chrome_profile(&app, &id, dir).await;
}

#[tauri::command]
async fn open_chrome(app: AppHandle, id: String) {
    store::open_chrome(&app, &id).await;
}

#[tauri::command]
async fn claim_gift(app: AppHandle, id: String, grant_id: Option<String>) {
    store::claim(&app, &id, grant_id).await;
}

#[tauri::command]
async fn set_autostart(app: AppHandle, enabled: bool) {
    let al = app.autolaunch();
    let _ = if enabled { al.enable() } else { al.disable() };
    store::publish(&app).await;
}

#[tauri::command]
async fn update_settings(app: AppHandle, settings: vault::Settings) {
    let (sc, fl) = (settings.shortcut, settings.floating);
    store::update_settings(&app, settings).await;
    apply_shortcut(&app, sc);
    apply_floating(&app, fl);
}

#[tauri::command]
fn get_history() -> Value {
    Value::Object(vault::load_history())
}

/// Kiểm tra bản cập nhật (từ GitHub Releases); nếu có thì ghi phiên bản để giao diện hiện nút Cập nhật.
async fn check_for_update(app: &AppHandle) {
    if let Ok(updater) = app.updater() {
        if let Ok(Some(u)) = updater.check().await {
            store::set_update_version(app, Some(u.version.clone())).await;
        }
    }
}

#[tauri::command]
async fn check_update(app: AppHandle) {
    check_for_update(&app).await;
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| e.to_string())?.ok_or("Không có bản cập nhật mới.")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
    #[allow(unreachable_code)]
    Ok(())
}

#[tauri::command]
fn open_guide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.hide();
    }
    // macOS: app ở chế độ phụ trợ (không icon dock) nên cửa sổ thường khó nổi lên trước;
    // tạm chuyển sang chế độ thường khi mở hướng dẫn, trả lại khi đóng.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("guide") {
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    if let Ok(w) = WebviewWindowBuilder::new(&app, "guide", WebviewUrl::App("huong-dan.html".into()))
        .title("Hướng dẫn — Quota AI")
        .inner_size(760.0, 840.0)
        .min_inner_size(480.0, 500.0)
        .resizable(true)
        .build()
    {
        #[cfg(target_os = "macos")]
        {
            let app2 = app.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    let _ = app2.set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
            });
        }
    }
}

/// Mở một liên kết ngoài (vd bencode.vn trong trang hướng dẫn) bằng trình duyệt hệ thống.
/// Chỉ nhận https:// để webview không mở được scheme lạ (file://, javascript:…).
#[tauri::command]
fn open_external(url: String) {
    if url.starts_with("https://") {
        let _ = login::open_in_browser(&url);
    }
}

#[tauri::command]
fn hide_popup(app: AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.hide();
    }
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

// ---------------------------------------------------------------- Khởi động

fn main() {
    let selftest = std::env::args().any(|a| a == "--selftest");
    let mut builder = tauri::Builder::default();
    if !selftest {
        // Chỉ một bản chạy: mở app lần nữa thì bật popup của bản đang chạy thay vì thêm icon thứ hai.
        // Tự kiểm tra thì bỏ qua, để chạy được cả khi bản thường đang mở.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| toggle_popup(app)));
    }
    builder
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _sc, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        toggle_popup(app);
                    }
                })
                .build(),
        )
        .manage(store::Store::new())
        .invoke_handler(tauri::generate_handler![
            get_state, refresh, start_login, cancel_login, add_candidate,
            remove_account, set_chrome_profile, open_chrome, claim_gift,
            set_autostart, update_settings, get_history, check_update, install_update,
            open_guide, open_external, hide_popup, quit_app
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            if selftest {
                selftest::run(handle);
                return Ok(());
            }

            let quit = MenuItem::with_id(app, "quit", "Thoát Quota AI", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&quit])?;
            // macOS: icon dạng template để tự đổi màu theo menubar sáng/tối
            #[cfg(target_os = "macos")]
            let tray = TrayIconBuilder::with_id("main").icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?);
            #[cfg(not(target_os = "macos"))]
            let tray = TrayIconBuilder::with_id("main").icon(Image::from_bytes(include_bytes!("../icons/tray-win.png"))?);
            tray.tooltip("Quota AI")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| {
                    if e.id() == "quit" {
                        app.exit(0);
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        toggle_popup(tray.app_handle());
                    }
                })
                .build(app)?;

            if let Some(w) = app.get_webview_window(POPUP) {
                let w2 = w.clone();
                w.on_window_event(move |e| {
                    if let WindowEvent::Focused(false) = e {
                        let _ = w2.hide();
                        LAST_HIDE.store(now_ms(), Ordering::Relaxed);
                    }
                });
            }

            // Áp dụng phím tắt toàn cục + cửa sổ nổi theo thiết lập đã lưu.
            let h2 = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let s = store::get_settings(&h2).await;
                apply_shortcut(&h2, s.shortcut);
                apply_floating(&h2, s.floating);
            });

            // Kiểm tra bản cập nhật (im lặng) lúc khởi động.
            let h3 = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                check_for_update(&h3).await;
            });

            // Làm mới ngay rồi theo chu kỳ
            tauri::async_runtime::spawn(async move {
                loop {
                    store::refresh_all(&handle).await;
                    let secs = store::refresh_interval_secs(&handle).await;
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("không chạy được ứng dụng");
}
