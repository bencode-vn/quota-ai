//! `claude-quota --selftest`: tự kiểm tra các khâu không cần người dùng rồi thoát.
//! Không mở trình duyệt, không đổi mã đăng nhập, không nhận quà; chỉ ghi rồi xóa một mục thử trong kho bí mật.

use crate::login::{self, Outcome};
use crate::{api, chrome, claude_code, codex, vault};
use std::time::Duration;
use tauri::AppHandle;
use tokio::time::{sleep, timeout};

pub fn run(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut fails = 0;
        let mut check = |name: &str, ok: bool, detail: String| {
            println!("{} {name} {detail}", if ok { "PASS" } else { "FAIL" });
            if !ok {
                fails += 1;
            }
        };

        // 1. Phiên Claude Code trên máy → profile, quota, quà
        println!("CC sources: {:?}", claude_code::sources());
        for c in claude_code::all() {
            match (api::profile(&c.access).await, api::usage(&c.access).await) {
                (Ok(p), Ok(u)) => {
                    let v = api::usage_view(&u);
                    let rows: Vec<String> = v["rows"].as_array().into_iter().flatten()
                        .map(|r| format!("{} {}%", r["title"].as_str().unwrap_or(""), r["percent"])).collect();
                    let gifts: Vec<String> = v["gifts"].as_array().into_iter().flatten()
                        .map(|g| format!("{} (usable={})", g["label"].as_str().unwrap_or(""), g["usable"])).collect();
                    check("CLAUDE_CODE", !rows.is_empty(), format!("{} | {} | {:?} | gifts={:?}", p.email, p.org_name, rows, gifts));
                }
                (p, u) => check("CLAUDE_CODE", false, format!("{}: {:?} {:?}", c.source, p.err(), u.err())),
            }
        }

        // 1b. Phiên Codex trên máy → quota (bỏ qua nếu máy chưa cài Codex, không tính là lỗi)
        println!("Codex sources: {:?}", codex::sources());
        for c in codex::all() {
            match codex::usage(&c.access, &c.account_id).await {
                Ok(u) => {
                    let v = codex::usage_view(&u);
                    let rows: Vec<String> = v["rows"].as_array().into_iter().flatten()
                        .map(|r| format!("{} {}%", r["title"].as_str().unwrap_or(""), r["percent"])).collect();
                    check("CODEX", !rows.is_empty(), format!("{} | {} | {:?} | {}",
                        u["email"].as_str().unwrap_or(""), codex::plan_label(&u), rows,
                        v["note"].as_str().unwrap_or("không có lượt reset")));
                }
                Err(e) => check("CODEX", false, format!("{}: {e}", c.source)),
            }
        }

        // 1c. Hồ sơ Chrome (chỉ in để tham khảo; máy có thể không cài Chrome)
        println!("Chrome profiles: {:?}",
            chrome::profiles().iter().map(|p| format!("{}={}", p.dir, p.name)).collect::<Vec<_>>());

        // 2. URL ủy quyền: đúng client, scope tối thiểu, redirect localhost, không còn scope org
        let pkce = api::Pkce::new();
        let url = api::authorize_url(&pkce, &api::redirect_uri(12345)).to_string();
        let url_ok = url.contains("client_id=9d1c250a")
            && url.contains("user%3Aprofile")
            && url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A12345%2Fcallback")
            && !url.contains("org%3Acreate_api_key");
        check("AUTH_URL", url_ok, url.chars().take(130).collect());

        // 3. Máy chủ localhost bắt được mã khi trình duyệt quay về
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        match login::start_server(tx) {
            Err(e) => check("CALLBACK_SERVER", false, e.to_string()),
            Ok(pending) => {
                let port = pending.port;
                let _ = reqwest::Client::new()
                    .get(format!("http://localhost:{port}/callback?code=SELFTEST&state=xyz"))
                    .send()
                    .await;
                let got = timeout(Duration::from_secs(5), rx.recv()).await.ok().flatten();
                let ok = matches!(got, Some(Outcome::Code { ref code, ref state }) if code == "SELFTEST" && state.as_deref() == Some("xyz"));
                check("CALLBACK_SERVER", ok, format!("{got:?}"));
                pending.cancel();
                sleep(Duration::from_millis(300)).await;
            }
        }

        // 4. Kho bí mật của hệ điều hành: ghi, đọc, xóa
        let id = format!("selftest-{}", api::now());
        let t = api::Tokens { access: "a".into(), refresh: "r".into(), expires_at: 1 };
        let saved = vault::save_tokens(&id, &t);
        let back = vault::load_tokens(&id);
        vault::delete_tokens(&id);
        check("VAULT", saved.is_ok() && back.is_some_and(|b| b.refresh == "r") && vault::load_tokens(&id).is_none(), format!("{saved:?}"));

        println!("SELFTEST {}", if fails == 0 { "OK" } else { "FAILED" });
        app.exit(if fails == 0 { 0 } else { 1 });
    });
}
