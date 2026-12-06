//! Đăng nhập Claude qua TRÌNH DUYỆT HỆ THỐNG (y như Claude Code) — không dùng cửa sổ web nhúng.
//!
//! Vì sao: trình duyệt của anh đã đăng nhập sẵn claude.ai và mọi tài khoản Google, nên chỉ cần bấm
//! "Authorize" một lần; không phải gõ lại mật khẩu, không bị Google chặn cửa sổ nhúng, dùng được bộ
//! chọn tài khoản của trình duyệt. Trang ủy quyền trước đây tưởng "treo" thực ra chỉ đang chờ bấm nút.
//!
//! App mở trang ủy quyền trong trình duyệt mặc định, đồng thời chạy một máy chủ localhost nhỏ. Sau khi
//! anh bấm Authorize, trình duyệt quay về `http://localhost:<port>/callback?code=...`; máy chủ bắt mã
//! rồi trả về một trang báo xong. Không cần dán tay.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug)]
pub enum Outcome {
    Code { code: String, state: Option<String> },
    Failed(String),
    Cancelled,
}

/// Máy chủ localhost đang chờ mã đăng nhập. Giữ để hủy khi người dùng bấm Hủy hoặc đã xong.
pub struct Pending {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

impl Pending {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

const PAGE_OK: &str = "<!doctype html><html lang=vi><meta charset=utf-8><title>Quota AI</title>\
<body style='font:16px -apple-system,Segoe UI,sans-serif;max-width:30rem;margin:16vh auto;text-align:center;color:#1f1e1c'>\
<h2 style='color:#c96442'>Đã đăng nhập xong</h2><p>Anh có thể đóng tab này và quay lại Quota AI trên thanh menu.</p></body>";
const PAGE_ERR: &str = "<!doctype html><html lang=vi><meta charset=utf-8><title>Quota AI</title>\
<body style='font:16px -apple-system,Segoe UI,sans-serif;max-width:30rem;margin:16vh auto;text-align:center;color:#1f1e1c'>\
<h2 style='color:#c8372d'>Chưa nhận được mã</h2><p>Anh đóng tab này rồi thử đăng nhập lại từ Quota AI.</p></body>";

fn http_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Tách query từ dòng yêu cầu "GET /callback?... HTTP/1.1".
fn parse_request(buf: &str) -> Option<(String, Vec<(String, String)>)> {
    let line = buf.lines().next()?;
    let target = line.split_whitespace().nth(1)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    Some((path.to_string(), params))
}

/// Mở URL trong trình duyệt mặc định của hệ điều hành.
pub fn open_in_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().map(|_| ())
}

/// Dựng máy chủ localhost nghe callback, trả về cổng đã bind. Khi có mã (hoặc lỗi/hết giờ) thì gửi qua `tx`.
/// Chỉ nhận đường dẫn `/callback`; đường dẫn khác trả 200 rỗng rồi tiếp tục chờ.
pub fn start_server(tx: UnboundedSender<Outcome>) -> std::io::Result<Pending> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();

    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(300); // 5 phút
        loop {
            if stop2.load(Ordering::Relaxed) {
                return;
            }
            if Instant::now() > deadline {
                let _ = tx.send(Outcome::Cancelled);
                return;
            }
            match listener.accept() {
                Ok((mut sock, _)) => {
                    let mut buf = [0u8; 8192];
                    let n = sock.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    match parse_request(&req) {
                        Some((path, params)) if path == "/callback" => {
                            let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                            let outcome = if let Some(code) = get("code") {
                                let _ = sock.write_all(http_response(PAGE_OK).as_bytes());
                                Outcome::Code { code, state: get("state") }
                            } else {
                                let _ = sock.write_all(http_response(PAGE_ERR).as_bytes());
                                Outcome::Failed(get("error_description").or(get("error")).unwrap_or_else(|| "Claude không trả mã đăng nhập.".into()))
                            };
                            let _ = tx.send(outcome);
                            return;
                        }
                        // Đường dẫn khác (vd. /favicon.ico): trả 200 rỗng, tiếp tục chờ /callback
                        _ => {
                            let _ = sock.write_all(http_response("").as_bytes());
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(_) => return,
            }
        }
    });

    Ok(Pending { stop, port })
}
