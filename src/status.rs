//! Trạng thái hệ thống (outage) của Anthropic và OpenAI, đọc từ trang statuspage công khai.
//! `indicator`: none | minor | major | critical | maintenance | unknown.

use crate::api;
use serde::Serialize;
use serde_json::Value;

const ANTHROPIC: &str = "https://status.anthropic.com/api/v2/status.json";
const OPENAI: &str = "https://status.openai.com/api/v2/status.json";

#[derive(Clone, Serialize, Default)]
pub struct Health {
    pub indicator: String,
    pub description: String,
}

async fn fetch(url: &str) -> Health {
    match api::send(api::client().get(url)).await {
        Ok(v) => Health {
            indicator: v.pointer("/status/indicator").and_then(Value::as_str).unwrap_or("unknown").to_string(),
            description: v.pointer("/status/description").and_then(Value::as_str).unwrap_or("").to_string(),
        },
        Err(_) => Health { indicator: "unknown".into(), description: "Không lấy được trạng thái".into() },
    }
}

pub async fn anthropic() -> Health {
    fetch(ANTHROPIC).await
}

pub async fn openai() -> Health {
    fetch(OPENAI).await
}
