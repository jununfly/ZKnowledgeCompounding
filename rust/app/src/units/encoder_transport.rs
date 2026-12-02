//! Hand-written glue (sB1b, ADR-0022 §五 Open-1(b) 的首个载体):
//! `unit-encoder-transport <fn> <json-array>`.
//!
//! Rust provider transport for Ollama `/api/embed` (nomic 768). Open-1(b) 拍板：transport 段
//! 可由 Rust 实现、接线片完成后即生产 owner；采样语义/模型本体仍不迁（0021 录制纪律）。本单元
//! 只发一次 HTTP、解析、校验维度——真模型的非确定性在录制期由 fake-Ollama / 故障注入钉住。
//!
//! 四项设计（见 `docs/plans/dp-driven/data-storage-domain/context-sB1b.md`）：
//!   ① transport 选型 = 手写极简 HTTP/1.1 over `tokio::net`（R19 零新 crate，仅 tokio feature）。
//!   ② 代理姿势 = no-proxy：直连 base_url，绝不读 env `http_proxy`（localhost 经 Clash 会无限挂起，
//!      对齐 `encoder.py:30` no-proxy opener）。
//!   ③ degrade 口径 = 混合：条数/维度不符镜像 `encoder.py:67/72` 模板字面（与 oracle 逐字节等价）；
//!      网络/连接失败发固定字面量 [`NETWORK_FAIL_LITERAL`]（urllib 错误串环境相关、本就不可录制钉死）。
//!   产 merge 的 `encoder_vector` / `encoder_fail`（`search_domain::run_merge` 的入参位）——只供数据、不动胶合。
//!
//! 降级不抛异常（availability-over-completeness，承 sA1 纪律）：任何 transport 失败 ⇒
//! `degraded=true` + `encoder_fail`，`encoder_vector=null`。

use std::process::ExitCode;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// ③ 网络/连接失败 / 非 200 的固定降级字面量（决策：不可录制复现 urllib 文案，规范化）。
pub(crate) const NETWORK_FAIL_LITERAL: &str = "embed 调用失败: transport error";

/// ① 解析 `http://host:port`（明文、无 TLS——Ollama 本机）。拒绝 https（本票不实现 TLS 传输）。
pub(crate) fn parse_http_url(base_url: &str) -> Result<(String, u16), String> {
    let rest = base_url
        .strip_prefix("http://")
        .ok_or_else(|| "embed 调用失败: non-http base_url".to_string())?;
    let (authority, _path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err("embed 调用失败: empty host".to_string());
    }
    // host:port — IPv6 未用（Ollama 本机为 127.0.0.1/localhost）。
    let (host, port) = authority
        .rsplit_once(':')
        .map(|(h, p)| (h.to_string(), p.parse::<u16>().unwrap_or(11434)))
        .unwrap_or((authority.to_string(), 11434));
    Ok((host, port))
}

/// ③ 从 `/api/embed` 的 JSON 响应取 `embeddings`，镜像 `encoder.py:65-73` 的条数/维度校验模板。
/// Ok(vector) = 单条 768（或 expected_dim）维向量；Err(msg) = 降级字面串（与 Python 同形）。
fn parse_embed(body: &Value, expected_dim: usize, model: &str, count: usize) -> Result<Vec<f64>, String> {
    let vecs = body.get("embeddings");
    // 条数不符（含 embeddings 缺失/非数组/长度不等）——镜像 `期望 {count}，收到 {type(vecs)}`。
    let list = match vecs {
        Some(Value::Array(list)) if list.len() == count => list,
        other => {
            return Err(format!("embed 返回条数不符: 期望 {count}，收到 {}", py_type(other)));
        }
    };
    // 维度不符——镜像 `期望 {D}（{model}），收到 {got}`（got = len 或 None）。
    for v in list {
        match v {
            Value::Array(x) if x.len() == expected_dim => {}
            Value::Array(x) => return Err(dim_err(expected_dim, model, Some(x.len()))),
            _ => return Err(dim_err(expected_dim, model, None)),
        }
    }
    let first = list.first().and_then(Value::as_array).ok_or_else(|| {
        dim_err(expected_dim, model, None)
    })?;
    let vector = first
        .iter()
        .filter_map(Value::as_f64)
        .collect::<Vec<f64>>();
    if vector.len() != expected_dim {
        return Err(dim_err(expected_dim, model, Some(first.len())));
    }
    Ok(vector)
}

fn dim_err(expected_dim: usize, model: &str, got: Option<usize>) -> String {
    let shown = match got {
        Some(n) => n.to_string(),
        None => "None".to_string(),
    };
    format!("embed 维度不符: 期望 {expected_dim}（{model}），收到 {shown}")
}

/// Python `type(x)` 的可观察字面（仅用于条数不符模板，与 oracle 对齐）。
fn py_type(v: Option<&Value>) -> &'static str {
    match v {
        None | Some(Value::Null) => "<class 'NoneType'>",
        Some(Value::Array(_)) => "<class 'list'>",
        Some(Value::Object(_)) => "<class 'dict'>",
        Some(Value::String(_)) => "<class 'str'>",
        Some(Value::Bool(_)) => "<class 'bool'>",
        Some(Value::Number(_)) => "<class 'float'>",
    }
}

/// ①+② 单次 `/api/embed` POST：tokio::net 手写 HTTP/1.1、no-proxy、Connection: close、读至 EOF。
/// Ok(vector) / Err(③ 降级字面串)。非 http、连接失败、超时、非 200 一律 [`NETWORK_FAIL_LITERAL`] 族。
pub(crate) async fn embed_once(
    base_url: &str,
    text: &str,
    model: &str,
    expected_dim: usize,
    timeout_secs: f64,
) -> Result<Vec<f64>, String> {
    let (host, port) = parse_http_url(base_url)?;
    // 出参化：provider 本体不在此运行；请求体形状 = encoder.py:54（{"model","input"}）。
    let body = json!({ "model": model, "input": [text] });
    let payload = body.to_string();
    let request = format!(
        "POST /api/embed HTTP/1.1\r\n\
         Host: {host}:{port}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {payload}",
        payload.len()
    );

    let fut = async {
        // ② no-proxy：TcpStream 直连 host:port，不经任何 env 代理。
        let mut stream = TcpStream::connect((host.as_str(), port))
            .await
            .map_err(|_| NETWORK_FAIL_LITERAL.to_string())?;
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|_| NETWORK_FAIL_LITERAL.to_string())?;
        let mut buf: Vec<u8> = Vec::new();
        stream
            .read_to_end(&mut buf)
            .await
            .map_err(|_| NETWORK_FAIL_LITERAL.to_string())?;
        Ok::<Vec<u8>, String>(buf)
    };
    let raw = match tokio::time::timeout(std::time::Duration::from_secs_f64(timeout_secs), fut).await {
        Ok(r) => r?,
        Err(_) => return Err(NETWORK_FAIL_LITERAL.to_string()),
    };
    if raw.is_empty() {
        return Err(NETWORK_FAIL_LITERAL.to_string());
    }
    let text = String::from_utf8_lossy(&raw);
    let (head, resp_body) = match text.split_once("\r\n\r\n") {
        Some(x) => x,
        None => return Err(NETWORK_FAIL_LITERAL.to_string()),
    };
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 200 {
        return Err(NETWORK_FAIL_LITERAL.to_string());
    }
    let parsed: Value =
        serde_json::from_str(resp_body).map_err(|_| NETWORK_FAIL_LITERAL.to_string())?;
    parse_embed(&parsed, expected_dim, model, 1)
}

fn emit_encode(out: Value) -> ExitCode {
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    ExitCode::SUCCESS
}

/// ③ 统一封装：成功 ⇒ `encoder_vector`；失败 ⇒ `encoder_fail` + 降级（绝不抛异常）。
pub(crate) fn encode_outcome(vector: Result<Vec<f64>, String>) -> Value {
    match vector {
        Ok(v) => json!({
            "encoder_vector": v,
            "encoder_fail": null,
            "degraded": false,
            "degrade_reason": null,
        }),
        Err(msg) => json!({
            "encoder_vector": null,
            "encoder_fail": msg,
            "degraded": true,
            "degrade_reason": msg,
        }),
    }
}

/// Front-door for `unit-encoder-transport`（sB1b）。`embed`：读 `text`/`base_url`/`model`/`dim`/`timeout`，
/// 走真实 tokio::net transport（生产路径），把结果压成 merge 的 `encoder_vector`/`encoder_fail`。
/// 无 DB——不受 DSN 门控（与 `unit-search-domain` merge 分道）。kill switch 由 `super::dispatch` 处理。
pub fn run(name: &str, args: &[Value]) -> ExitCode {
    if name != "embed" {
        return super::fail(format!("unknown encoder-transport fn: {name}"));
    }
    let p = args.first().cloned().unwrap_or(Value::Null);
    let Some(text) = p.get("text").and_then(Value::as_str) else {
        return super::fail("arg text: expected string");
    };
    let base_url = p
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("ZKC_OLLAMA_URL").ok())
        .unwrap_or_else(|| "http://localhost:11434".to_string());
    let model = p.get("model").and_then(Value::as_str).unwrap_or("nomic-embed-text");
    let dim = p.get("dim").and_then(Value::as_f64).unwrap_or(768.0).max(0.0) as usize;
    let timeout = p.get("timeout").and_then(Value::as_f64).unwrap_or(60.0);

    let vector = crate::db::block_on(embed_once(&base_url, text, model, dim, timeout));
    emit_encode(encode_outcome(vector))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn fixed_vector(dim: usize) -> Vec<f64> {
        (0..dim).map(|i| i as f64 * 0.001).collect()
    }

    /// fake-Ollama：接受一条连接、直接写固定 200 + `embeddings`、半关闭（请求体小，无需先读）。
    async fn fake_ollama(resp_body: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                // 先排空请求（单条小写，一次 read 即得），否则 close 时内核发 RST → 客户端 read 报错。
                let mut drained = [0u8; 8192];
                let _ = sock.read(&mut drained).await;
                let frame = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = sock.write_all(frame.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn happy_768_returns_vector() {
        let vec = fixed_vector(768);
        let body = json!({ "embeddings": [vec.clone()] }).to_string();
        let url = fake_ollama(body).await;
        let got = embed_once(&url, "hello", "nomic-embed-text", 768, 5.0).await;
        assert_eq!(got.unwrap(), vec, "happy 768 向量原样透传");
    }

    #[tokio::test]
    async fn dim_mismatch_uses_oracle_template() {
        let body = json!({ "embeddings": [fixed_vector(512)] }).to_string();
        let url = fake_ollama(body).await;
        let err = embed_once(&url, "hello", "nomic-embed-text", 768, 5.0)
            .await
            .unwrap_err();
        assert_eq!(err, "embed 维度不符: 期望 768（nomic-embed-text），收到 512");
    }

    #[tokio::test]
    async fn count_mismatch_uses_oracle_template() {
        let body = json!({ "embeddings": [fixed_vector(768), fixed_vector(768)] }).to_string();
        let url = fake_ollama(body).await;
        let err = embed_once(&url, "hello", "nomic-embed-text", 768, 5.0)
            .await
            .unwrap_err();
        assert_eq!(err, "embed 返回条数不符: 期望 1，收到 <class 'list'>");
    }

    #[tokio::test]
    async fn connection_refused_is_fixed_literal() {
        // 绑一个端口再立即丢弃 ⇒ 该端口无人监听，connect 失败 → ③ 固定字面量。
        let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = format!("http://{}", probe.local_addr().unwrap());
        drop(probe);
        let err = embed_once(&dead, "hello", "nomic-embed-text", 768, 2.0)
            .await
            .unwrap_err();
        assert_eq!(err, NETWORK_FAIL_LITERAL);
    }

    #[tokio::test]
    async fn non_http_scheme_rejected() {
        let err = embed_once("https://x/api", "hi", "m", 768, 1.0).await.unwrap_err();
        assert_eq!(err, "embed 调用失败: non-http base_url");
    }

    /// sA1 缺口面（0022 §四 sB1b「维度配对错降级」）：列维度 4096 与 encoder 返回 768 配对错
    /// → 维度校验失败降级（不静默混用）。锁定 ticket:18 的 dim-pairing 语义。
    #[tokio::test]
    async fn column_pairing_mismatch_degrades() {
        let body = json!({ "embeddings": [fixed_vector(768)] }).to_string();
        let url = fake_ollama(body).await;
        let err = embed_once(&url, "hello", "qwen3-embedding", 4096, 5.0)
            .await
            .unwrap_err();
        assert_eq!(err, "embed 维度不符: 期望 4096（qwen3-embedding），收到 768");
    }
}
