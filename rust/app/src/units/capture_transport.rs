//! sB2 (ADR-0022 §四): Rust provider transport for Ollama `/api/tags` (health) + `/api/chat`
//! (signal A decision) — the capture-side siblings of `encoder_transport.rs` (sB1b, /api/embed).
//! Same four design decisions (① hand-written HTTP/1.1 over tokio::net, ② no-proxy, ③ fixed
//! failure semantics, ④ base_url injected — fake-Ollama in recording).
//!
//! Failure mirroring (`routing.py`):
//!   * `health()`（routing.py:80-87）: any transport failure → False（route_text 自动降级离线）。
//!   * `chat_json`（routing.py:89-113）: any transport/parse failure → None（信号缺失 →
//!     在线 abstain-llm / 离线兜底）。decisions 绝不抛异常——capture 流程不因路由失败阻塞。

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::encoder_transport::parse_http_url;

pub(crate) const SYSTEM_PROMPT: &str = concat!(
    "你是 ZKC 双轨分类器。只输出 JSON：",
    r#"{"track":"static|dynamic|vague","confidence":0到1,"reason":"一句话"}。"#,
    "track 定义：",
    "static=客观事实/时间线/长生命周期（此刻可信、未来可更新）；",
    "dynamic=当下行动/短生命周期/易腐化（此刻有用、快速衰减）；",
    "vague=不确定/含糊/需再确认/未想清楚。",
    "若信息不足以判断或表述含糊，track 必须为 vague。不要猜测。"
);

pub(crate) const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
const HEALTH_TIMEOUT_SECS: f64 = 5.0; // routing.py:84 同款
const CHAT_TIMEOUT_SECS: f64 = 120.0; // routing.py:74 默认 timeout

/// ② no-proxy 单次 HTTP 请求（GET/POST 共用骨架）：直连、Connection: close、读至 EOF。
/// Ok((status, body)) / Err(())（健康/对话面无降级字面契约——失败统一折叠为 bool/None）。
async fn http_once(
    base_url: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    timeout_secs: f64,
) -> Result<(u16, String), ()> {
    let (host, port) = parse_http_url(base_url).map_err(|_| ())?;
    let head = match body {
        Some(payload) => format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        ),
        None => format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
        ),
    };
    let fut = async {
        let mut stream = TcpStream::connect((host.as_str(), port)).await.map_err(|_| ())?;
        stream.write_all(head.as_bytes()).await.map_err(|_| ())?;
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.map_err(|_| ())?;
        Ok::<Vec<u8>, ()>(buf)
    };
    let raw = tokio::time::timeout(std::time::Duration::from_secs_f64(timeout_secs), fut)
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;
    let text = String::from_utf8_lossy(&raw);
    let (resp_head, resp_body) = text.split_once("\r\n\r\n").ok_or(())?;
    let status = resp_head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or(())?;
    Ok((status, resp_body.to_string()))
}

/// `OllamaClient.health`（routing.py:80-87）：GET /api/tags → status==200；任何失败 → False。
pub(crate) async fn health_once(base_url: &str) -> bool {
    matches!(http_once(base_url, "GET", "/api/tags", None, HEALTH_TIMEOUT_SECS).await,
        Ok((200, _)))
}

/// Mirror `chat_json` 的 decision 抽取（routing.py:109-113）：`re.search(r"\{.*\}", DOTALL)`
/// = 首个 `{` 到**末个** `}` 的贪心匹配；解析失败 → None。
fn extract_decision(content: &str) -> Option<Value> {
    let start = content.find('{')?;
    let end = content.rfind('}')?;
    if end < start {
        return None;
    }
    serde_json::from_str(&content[start..=end]).ok()
}

/// `OllamaClient.chat_json`（routing.py:89-113）：POST /api/chat（format=json、temperature=0），
/// 解析 `message.content` 中的 decision dict；任何失败 → None。
pub(crate) async fn chat_once(base_url: &str, user: &str, model: &str) -> Option<Value> {
    let payload = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": user},
        ],
        "format": "json",
        "stream": false,
        "options": {"temperature": 0},
    })
    .to_string();
    let (status, body) = http_once(base_url, "POST", "/api/chat", Some(&payload), CHAT_TIMEOUT_SECS)
        .await
        .ok()?;
    if status != 200 {
        return None;
    }
    let parsed: Value = serde_json::from_str(&body).ok()?;
    let content = parsed.get("message")?.get("content")?.as_str()?;
    extract_decision(content)
}

pub(crate) fn default_base_url() -> String {
    std::env::var("ZKC_OLLAMA_URL").unwrap_or_else(|_| DEFAULT_OLLAMA_URL.to_string())
}

pub(crate) fn default_corpus_path() -> String {
    std::env::var("ZKC_LEXICAL_CORPUS").unwrap_or_else(|_| "data/lexical_corpus.json".to_string())
}

pub(crate) fn default_llm_model() -> String {
    "qwen2.5-coder:1.5b".to_string() // routing.py:38 DEFAULT_LLM_MODEL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_decision_mirrors_greedy_regex() {
        // re.search(r"\{.*\}", DOTALL)：首个 { 到末个 }
        let v = extract_decision(r#"prefix {"track":"vague","confidence":0.3} suffix"#).unwrap();
        assert_eq!(v["track"], "vague");
        assert!(extract_decision("no braces here").is_none());
        assert!(extract_decision("broken {json").is_none());
        // 嵌套：贪心取最外层
        let v = extract_decision(r#"{"a":{"b":1}}"#).unwrap();
        assert_eq!(v["a"]["b"], 1);
    }

    #[tokio::test]
    async fn dead_ollama_health_is_false() {
        let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = format!("http://{}", probe.local_addr().unwrap());
        drop(probe);
        assert!(!health_once(&dead).await, "离线兜底前提：health 失败=False 不抛");
    }

    #[tokio::test]
    async fn dead_ollama_chat_is_none() {
        let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = format!("http://{}", probe.local_addr().unwrap());
        drop(probe);
        assert!(chat_once(&dead, "hi", "m").await.is_none(), "信号缺失=None（routing.py:108）");
    }
}
