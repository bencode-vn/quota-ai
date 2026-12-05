//! Gọi API Claude. Endpoint và tham số lấy từ Claude Code 2.1.337 (API nội bộ, có thể đổi).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
pub const AUTHORIZE_URL: &str = "https://claude.com/cai/oauth/authorize";
pub const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
pub const BASE: &str = "https://api.anthropic.com";
/// Bộ scope tối thiểu app cần: profile (email, tổ chức) + inference (endpoint usage) + sessions.
/// Không xin các scope org (create_api_key, desktop_config...) vì tài khoản Team thường không cấp,
/// gây "Authorization failed". Đã kiểm chứng 05/12/2026: bộ này hiện đúng trang đồng ý.
pub const SCOPES: &str = "user:profile user:inference user:sessions:claude_code";
/// Có User-Agent của Claude Code thì API usage mới trả khối quà `cedar_ember`.
pub const USER_AGENT: &str = "claude-cli/2.1.337 (external, cli)";

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// Unix giây
    pub expires_at: i64,
}

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    Http(u16, String),
    Other(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Phiên đăng nhập hết hiệu lực, hãy xóa và đăng nhập lại tài khoản này."),
            // 429: bị giới hạn tần suất GỌI API (không phải hết quota của tài khoản). Tự khỏi sau ít phút.
            ApiError::Http(429, _) => write!(f, "Đang bị giới hạn tần suất hỏi hạn mức (không phải anh hết quota). App sẽ tự thử lại."),
            ApiError::Http(c, b) => write!(f, "Lỗi HTTP {c}: {}", b.chars().take(160).collect::<String>()),
            ApiError::Other(m) => write!(f, "{m}"),
        }
    }
}

impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        ApiError::Other(format!("Lỗi mạng: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// Một client dùng chung cho mọi lời gọi (Claude và Codex). User-Agent mặc định là của Claude Code;
/// Codex ghi đè bằng header `user-agent` riêng trên từng request.
pub(crate) fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(std::time::Duration::from_secs(25))
            .build()
            .expect("HTTP client")
    })
}

/// Gửi request, xử lý mã trạng thái chung: 401 → Unauthorized, ngoài 2xx → Http, còn lại parse JSON.
pub(crate) async fn send(req: reqwest::RequestBuilder) -> Result<Value> {
    let resp = req.send().await?;
    let status = resp.status().as_u16();
    let text = resp.text().await?;
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    if !(200..300).contains(&status) {
        return Err(ApiError::Http(status, text));
    }
    serde_json::from_str(&text).map_err(|e| ApiError::Other(format!("Phản hồi không đọc được: {e}")))
}

fn authed(req: reqwest::RequestBuilder, access: &str) -> reqwest::RequestBuilder {
    req.bearer_auth(access).header("anthropic-beta", "oauth-2025-04-20")
}

// ---------------------------------------------------------------- OAuth

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl Pkce {
    pub fn new() -> Self {
        let rnd = |n: usize| {
            let mut b = vec![0u8; n];
            rand::thread_rng().fill_bytes(&mut b);
            URL_SAFE_NO_PAD.encode(b)
        };
        let verifier = rnd(32);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Pkce { verifier, challenge, state: rnd(24) }
    }
}

/// Địa chỉ trình duyệt quay về sau khi bấm Authorize (khớp cổng máy chủ localhost đang nghe).
pub fn redirect_uri(port: u16) -> String {
    format!("http://localhost:{port}/callback")
}

pub fn authorize_url(p: &Pkce, redirect: &str) -> url::Url {
    let mut u = url::Url::parse(AUTHORIZE_URL).expect("authorize url");
    u.query_pairs_mut()
        .append_pair("code", "true")
        .append_pair("client_id", CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", SCOPES)
        .append_pair("code_challenge", &p.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &p.state);
    u
}

fn tokens_from(v: &Value, old_refresh: Option<&str>) -> Result<Tokens> {
    let access = v["access_token"].as_str().ok_or_else(|| ApiError::Other("Không có access_token".into()))?;
    let refresh = v["refresh_token"].as_str().or(old_refresh).unwrap_or_default();
    let exp = v["expires_in"].as_i64().unwrap_or(3600);
    Ok(Tokens { access: access.into(), refresh: refresh.into(), expires_at: now() + exp })
}

pub async fn exchange(code: &str, pkce: &Pkce, redirect: &str) -> Result<Tokens> {
    let body = json!({
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": redirect,
        "client_id": CLIENT_ID,
        "code_verifier": pkce.verifier,
        "state": pkce.state,
    });
    let v = send(client().post(TOKEN_URL).json(&body)).await?;
    tokens_from(&v, None)
}

pub async fn refresh(t: &Tokens) -> Result<Tokens> {
    let body = json!({
        "grant_type": "refresh_token",
        "refresh_token": t.refresh,
        "client_id": CLIENT_ID,
        "scope": SCOPES,
    });
    match send(client().post(TOKEN_URL).json(&body)).await {
        Ok(v) => tokens_from(&v, Some(&t.refresh)),
        Err(ApiError::Http(400, _)) | Err(ApiError::Http(403, _)) => Err(ApiError::Unauthorized),
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------- Calls

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: String,
    pub email: String,
    pub org_name: String,
    pub org_uuid: String,
}

pub async fn profile(access: &str) -> Result<Profile> {
    let v = send(authed(client().get(format!("{BASE}/api/oauth/profile")), access)).await?;
    let s = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(Profile {
        id: s("/account/uuid"),
        email: s("/account/email"),
        org_name: s("/organization/name"),
        org_uuid: s("/organization/uuid"),
    })
}

pub async fn usage(access: &str) -> Result<Value> {
    send(authed(client().get(format!("{BASE}/api/oauth/usage?at_wall=1&cedar_ember=1&skip_spend=1")), access)).await
}

/// Nhận quà reset. `program` = "cedar_ember" (cần grant_id) hoặc "juniper_tide".
pub async fn claim(access: &str, org_uuid: &str, program: &str, grant_id: Option<&str>) -> Result<Value> {
    let mut body = json!({ "program": program });
    if let Some(g) = grant_id {
        body["grant_id"] = json!(g);
        body["request_id"] = json!(uuid::Uuid::new_v4().to_string());
    }
    let url = format!("{BASE}/api/organizations/{org_uuid}/reset_rate_limits");
    send(authed(client().post(url).json(&body), access)).await
}

pub fn describe_claim(v: &Value) -> String {
    let left = v["resets_left"].as_i64().map(|n| format!(" Còn {n} lượt.")).unwrap_or_default();
    match v["result"].as_str().unwrap_or("") {
        "reset" => format!("Đã reset giới hạn.{left}"),
        "already_used" => "Quà này đã được dùng.".into(),
        "not_limited" => "Chưa cần dùng: giới hạn hiện chưa chạm ngưỡng.".into(),
        "cooldown" => "Đang trong thời gian chờ, thử lại sau.".into(),
        "ineligible" => "Tài khoản không đủ điều kiện nhận.".into(),
        other => format!("Không nhận được ({other}{}).", v["reason"].as_str().map(|r| format!(", {r}")).unwrap_or_default()),
    }
}

/// Rút gọn phản hồi usage thành dữ liệu cho giao diện: các dòng hạn mức, quà.
pub fn usage_view(u: &Value) -> Value {
    let mut rows = vec![];
    if let Some(limits) = u["limits"].as_array().filter(|a| !a.is_empty()) {
        for l in limits {
            let kind = l["kind"].as_str().unwrap_or("");
            let (title, window) = match kind {
                "session" => ("Phiên 5 giờ".to_string(), 18000),
                "weekly_all" => ("Tuần".to_string(), 604800),
                "weekly_scoped" => (format!("Tuần · {}", l.pointer("/scope/model/display_name").and_then(Value::as_str).unwrap_or("riêng")), 604800),
                k => (k.to_string(), 0),
            };
            rows.push(json!({ "title": title, "percent": l["percent"].as_f64().unwrap_or(0.0), "resets_at": l["resets_at"], "window_secs": window }));
        }
    } else {
        for (k, t, w) in [("five_hour", "Phiên 5 giờ", 18000), ("seven_day", "Tuần", 604800)] {
            rows.push(json!({ "title": t, "percent": u[k]["utilization"].as_f64().unwrap_or(0.0), "resets_at": u[k]["resets_at"], "window_secs": w }));
        }
    }
    let mut gifts = vec![];
    if u["cedar_ember"]["eligible"].as_bool() == Some(true) {
        for g in u["cedar_ember"]["grants"].as_array().into_iter().flatten() {
            if g["resets_left"].as_i64().unwrap_or(0) <= 0 {
                continue;
            }
            let usable = g["usable_now"].as_bool().unwrap_or(false) && !g["paused"].as_bool().unwrap_or(false);
            gifts.push(json!({
                "id": g["id"], "label": g["label"], "resets_left": g["resets_left"],
                "ends_at": g["ends_at"], "usable": usable, "reason": g["unavailable_reason"],
            }));
        }
    }
    let juniper = u["juniper_tide"]["eligible"].as_bool() == Some(true) && u["juniper_tide"]["available"].as_bool() == Some(true);
    json!({ "rows": rows, "gifts": gifts, "juniper": juniper,
            "session_percent": rows.first().and_then(|r| r["percent"].as_f64()).unwrap_or(0.0) })
}
