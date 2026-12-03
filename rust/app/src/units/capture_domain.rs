//! sB2 (ADR-0022 §四): `zkc_capture` success-path front door —撤 `mcp_stdio.rs` 的
//! 「ingest path not ported」拒绝臂。单真相源：`run_capture` 同时被
//!   * `mcp_stdio::call_tool`（生产面，响应体含真实 uuid），与
//!   * `unit-capture capture`（录制面，输出经 [`project`] 哑掉 uuid —— D1 投影契约）
//! 消费。
//!
//! Per-doc pipeline mirrors `capture.py:94-145` + `ingest.py:104-140`:
//!   injection markers (capture.py:103) → health no-proxy 探活（routing.py:317）→
//!   /api/chat decision（signal A）→ 词法 fit+predict（signal B, D3 全量移植）→
//!   sA2 merge（routing_domain::run_merge 复用）→ node INSERT（pg.py:112-137 insert 分支）→
//!   VAGUE ⇒ review_queue 'classify' enqueue（pg.py:875-888）→ decay 初始化 UPDATE
//!   （pg.py:331-360 update_decay 轻量路径同款：decay_score=0 + version_seq+1）。
//!
//! Byte-parity 口径：
//!   * 随机值（gen_random_uuid node id）在录制面经 [`project`] 哑成 `"<uuid>"`（D1 拍板：
//!     投影契约。生产响应体保持真实 uuid 不变）；新 node 行带 `@@ingest@@` title sentinel，
//!     dump.sh 谓词排除（sA3 先例）→ effects 既有基线不变。
//!   * audit 事件（capture.py:113-133）Rust 前门**不发**（D2 拍板：MCP 响应体不含 audit，
//!     协议面无差异；有意分歧记 ADR-0022 §七）。
//!   * 逐 doc 校验：全量预校验（拒绝在先、零写入）——Python capture.py 同日消除惰性校验
//!     分歧后两侧一致（余留清单 #2 全清，2026-12-03）。

use serde_json::{Map, Value, json};

use super::capture_lexical::Lexical;
use super::capture_transport::{chat_once, default_base_url, default_corpus_path, default_llm_model, health_once};
use super::routing_domain::run_merge;

const VAGUE: &str = "unrouted";
pub(crate) const CAPTURE_NOT_PORTED_LITERAL: &str =
    "handler 执行失败：ValueError: zkc_capture ingest path not ported (uuid4/now/Ollama — Q5 write boundary)";
const CLASSIFY_ACTION: &str = "classify"; // ingest.py:101
const CAPTURE_PROFILE: &str = "capture";
const MAX_DOCUMENTS_PER_CALL: usize = 1000; // capture.py:36
const GATE_NOTE: &str = "DecisionRouter + 双信号弃权 + review_queue 人审";
const NOTE: &str = "不可信内容只作纯文本存储；注入标记仅留痕，不构成任何写授权";

/// tuning 读取（review 修复：不硬编码）——与 `routing.py:317` / `DecisionRouter.__init__`
/// 同源：环境变量显式覆盖 > tuning 默认镜像（`routing_domain.rs` DEFAULT_* 常量，即
/// `tuning.ROUTING_LLM_CONF_GATE=0.5` / `ROUTING_REQUIRE_DUAL_SIGNAL=True` 的注册值）。
/// Python oracle harness（scripts/zkc_capture.py）以 `tuning.get(...)` 为缺省传同参 →
/// tuning 覆盖时两侧同源，不再静默分叉。
pub(crate) fn llm_gate_from_env() -> f64 {
    std::env::var("ZKC_ROUTING_LLM_CONF_GATE")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(super::routing_domain::DEFAULT_LLM_GATE)
}
pub(crate) fn require_dual_from_env() -> bool {
    std::env::var("ZKC_ROUTING_REQUIRE_DUAL_SIGNAL")
        .ok()
        .map(|v| !matches!(v.as_str(), "0" | "false" | "False" | "no"))
        .unwrap_or(super::routing_domain::DEFAULT_REQUIRE_DUAL)
}

/// D1 投影契约：录制面把逐条 `node_id` 哑成 `"<uuid>"`（随机值永不穿 stdout）。
pub(crate) fn project(response: &Value) -> Value {
    let mut out = response.clone();
    if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
        for item in items {
            if item.get("node_id").is_some() {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("node_id".into(), json!("<uuid>"));
                }
            }
        }
    }
    out
}

/// 单条 doc 的 transport 信号采集（health / chat / lexical）+ sA2 merge。
/// 返回 merge 后的 RoutingResult（8 字段序，与生产 route_text 同形）。
async fn route_doc(
    base_url: &str,
    model: &str,
    text_for_routing: &str,
    llm_gate: f64,
    lexical: Option<&Lexical>,
    require_dual: bool,
) -> Value {
    // routing.py:317-318 自动离线探测
    let healthy = health_once(base_url).await;
    // signal A（routing.py:320-324）：仅在线时 predict
    let decision = if healthy {
        chat_once(base_url, text_for_routing, model).await
    } else {
        None
    };
    // signal B（routing.py:326-329）
    let (lex_track, lex_conf) = match lexical {
        Some(l) if l.present() => {
            let (t, c) = l.predict(text_for_routing);
            (t, c)
        }
        _ => (None, 0.0),
    };
    let params = json!({
        "decision": decision.unwrap_or(Value::Null),
        "llm_available": true,       // 生产 handler wiring.py:53（_LazyRouters 恒 True）
        "client_healthy": healthy,
        "llm_gate": llm_gate,
        "lexical_present": lexical.map(|l| l.present()).unwrap_or(false),
        "lex_track": lex_track,
        "lex_conf": lex_conf,
        "lex_gate": lexical.map(|l| l.gate).unwrap_or(0.0),
        "require_dual": require_dual,
    });
    run_merge(&params).expect("run_merge is infallible for known params")
}

/// `zkc_capture` success path。`valid_from`：录制面固定字面；生产面由调用方注入 now。
/// `web_face`（sB3，Open-2 选项 ii）：web 前门专用 opt-in——items 追加 RoutingResult 摘要
/// 字段（confidence/aborted/llm_track/lexical_track/lexical_gate/lexical_gate_source，
/// `web/app.py::capture_note` 摘要契约所需；Python capture.py items 契约**不**含这些字段，
/// 故默认面（false）保持与 oracle 字节等价），且调用方不投影 uuid（web 需真实 node_id）。
/// `encoder_cfg`（sB3 ticket:28，DoD「encoder 向量供给」补课）：opt-in `encoder` 对象
/// （形状同 `zkc_query`：{base_url?, model?, dim?, timeout?}）——在对象在场时逐 doc 对
/// `text_for_routing` 走 sB1b `embed_once`，Ok → INSERT 带 embedding（列无固定维度，
/// nomic 768 默认）；**Err → NULL（降级绝不抛，承 sA1 纪律；召回面上该 node 自然缺席）**。
/// 缺省（无对象）= `embedding NULL`，与 Python capture 现网逐字节一致 ⇒ 既有金标零重录。
/// 退路：`RUST_ANYTHING_MCP_ENCODER=off|original|0`（zkc_query 同款主阀）即使带对象也退 NULL。
/// 可观察面：web_face items 增 `embedding_present`（默认面 parity 不暴露——Python oracle
/// 契约无此字段）。
pub(crate) async fn run_capture(
    dsn: &str,
    documents: &[Value],
    valid_from: &str,
    base_url: &str,
    corpus_path: &str,
    llm_gate: f64,
    require_dual: bool,
    web_face: bool,
    encoder_cfg: Option<&Value>,
) -> Result<Value, String> {
    let model = default_llm_model();
    let lexical = {
        let examples = super::capture_lexical::load_corpus(corpus_path);
        if examples.is_empty() {
            None
        } else {
            Some(Lexical::new().fit(&examples))
        }
    };
    let pool = crate::db::acquire(dsn).await?;

    // —— encoder 供给参数解析（ticket:28；形状/缺省同 search_domain.rs:180-190）——
    let encoder_off = std::env::var("RUST_ANYTHING_MCP_ENCODER")
        .is_ok_and(|v| matches!(v.as_str(), "off" | "original" | "0"));
    let enc = if encoder_off { None } else { encoder_cfg.filter(|v| v.is_object()) };
    let enc_cfg = enc.unwrap_or(&Value::Null);
    let enc_base = enc_cfg
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| std::env::var("ZKC_OLLAMA_URL").ok())
        .unwrap_or_else(|| "http://localhost:11434".to_string());
    let enc_model = enc_cfg.get("model").and_then(Value::as_str).unwrap_or("nomic-embed-text");
    let enc_dim = enc_cfg.get("dim").and_then(Value::as_f64).unwrap_or(768.0).max(0.0) as usize;
    let enc_timeout = enc_cfg.get("timeout").and_then(Value::as_f64).unwrap_or(60.0);

    // capture.py:78-80 量级节流——MAX_DOCS 校验只在此处一份（review 修复：前门
    // mcp_stdio 不再重复；Err 经 mcp_stdio 的 ValueError 包装得到同一字面）。
    if documents.len() > MAX_DOCUMENTS_PER_CALL {
        return Err(format!(
            "单次 capture 文档数上限 {MAX_DOCUMENTS_PER_CALL}（收到 {}），请分批",
            documents.len()
        ));
    }

    let mut items: Vec<Value> = Vec::new();
    let mut untrusted_items = 0usize;
    let mut all_markers: Vec<String> = Vec::new();

    for doc in documents {
        let title = doc.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if title.is_empty() {
            return Err("每条 document 必须带非空 title".into());
        }
        let content = doc.get("content").and_then(Value::as_str).map(str::to_string);
        // injection 留痕（capture.py:103；D2：只进响应体统计，不发 audit）
        let raw_content = content.clone().unwrap_or_default();
        let markers: Vec<String> = if raw_content.is_empty() {
            Vec::new()
        } else {
            match injection_detection_rs::port::detect_injection_markers(json!(raw_content)) {
                Ok(Value::Array(list)) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                Ok(_) => Vec::new(),
                Err(e) => return Err(e),
            }
        };

        let text_for_routing = match &content {
            Some(c) => format!("{title} {c}"),
            None => title.clone(),
        };
        let result = route_doc(&base_url, &model, &text_for_routing, llm_gate, lexical.as_ref(), require_dual).await;
        let track = result.get("track").and_then(Value::as_str).unwrap_or(VAGUE).to_string();
        let llm_conf = result.get("llm_conf").and_then(Value::as_f64);
        let aborted = result.get("aborted").and_then(Value::as_str).unwrap_or("");

        // node INSERT（pg.py:112-137 insert 分支；id/时间戳走列默认）。embedding：
        // encoder opt-in 在场 → embed_once 供给（Err 降级 NULL，绝不抛）；缺省 → NULL。
        let embedding: Option<Vec<f64>> = match enc {
            Some(_) => {
                super::encoder_transport::embed_once(&enc_base, &text_for_routing, enc_model, enc_dim, enc_timeout)
                    .await
                    .ok()
            }
            None => None,
        };
        let emb_sql = embedding.as_ref().map(|v| {
            format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
        });
        let rc: Option<f64> = if track != VAGUE { llm_conf } else { None };
        let new_id: String = sqlx::query_scalar(
            "INSERT INTO public.node (track, routing_confidence, title, content, valid_from, embedding) \
             VALUES ($1::track_kind, $2, $3, $4, $5::timestamptz, $6::vector) \
             RETURNING id::text",
        )
        .bind(&track)
        .bind(rc)
        .bind(&title)
        .bind(&content)
        .bind(valid_from)
        .bind(&emb_sql)
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("node insert: {e}"))?;

        // VAGUE ⇒ review_queue 'classify' enqueue（ingest.py:138-139, reason=result.aborted）
        if track == VAGUE {
            sqlx::query(
                "INSERT INTO public.review_queue (node_id, action, reason) \
                 VALUES ($1::uuid, $2, $3)",
            )
            .bind(&new_id)
            .bind(CLASSIFY_ACTION)
            .bind(aborted)
            .execute(&pool)
            .await
            .map_err(|e| format!("enqueue: {e}"))?;
        }

        // decay 初始化（余留清单 #3 分歧消除，2026-12-03）：新 node review_interval=None
        // ⇒ compute_decay_score 恒 0.0（decay.py:96-98）。此前省略 UPDATE 导致 Rust 新行
        // version_seq=1，与生产 `pg.update_decay` +1 → 2 的 OCC 语义分歧；现补同款轻量
        // UPDATE（decay_score 是派生列，不写 node_history、不 bump tx_from，pg.py:331-360）。
        let score = 0.0f64;
        sqlx::query(
            "UPDATE public.node SET decay_score = $1, version_seq = version_seq + 1 \
             WHERE id = $2::uuid",
        )
        .bind(score)
        .bind(&new_id)
        .execute(&pool)
        .await
        .map_err(|e| format!("decay init: {e}"))?;
        let untrusted = !markers.is_empty();
        if untrusted {
            untrusted_items += 1;
            for m in &markers {
                if !all_markers.contains(m) {
                    all_markers.push(m.clone());
                }
            }
        }
        let mut item = Map::new();
        item.insert("node_id".into(), json!(new_id));
        item.insert("track".into(), json!(track));
        item.insert("vague".into(), json!(track == VAGUE));
        item.insert(
            "routing_source".into(),
            json!(result.get("source").and_then(Value::as_str).unwrap_or("")),
        );
        item.insert("decay_score".into(), json!(score));
        item.insert("untrusted".into(), json!(untrusted));
        item.insert("injection_markers".into(), json!(markers));
        item.insert("writes".into(), json!(["node"]));
        if web_face {
            // web 摘要契约（web/app.py capture_note 返回体）：RoutingResult 字段 + 词法门槛。
            item.insert(
                "confidence".into(),
                result.get("confidence").cloned().unwrap_or(json!(0.0)),
            );
            item.insert(
                "aborted".into(),
                result.get("aborted").cloned().unwrap_or(Value::Null),
            );
            item.insert(
                "llm_track".into(),
                result.get("llm_track").cloned().unwrap_or(Value::Null),
            );
            item.insert(
                "lexical_track".into(),
                result.get("lexical_track").cloned().unwrap_or(Value::Null),
            );
            item.insert(
                "lexical_gate".into(),
                json!(lexical.as_ref().map(|l| l.gate)),
            );
            item.insert(
                "lexical_gate_source".into(),
                json!(lexical.as_ref().map(|l| l.gate_source)),
            );
            item.insert("embedding_present".into(), json!(embedding.is_some()));
        }
        items.push(Value::Object(item));
    }

    // 响应体字段序 == capture.py:142-149 dict 插入序。
    let mut out = Map::new();
    out.insert("profile".into(), json!(CAPTURE_PROFILE));
    out.insert("profile_enabled".into(), json!(true));
    out.insert("allowed_writes".into(), json!(["node"]));
    out.insert(
        "forbidden_writes".into(),
        json!(["distill/trigger", "history/delete", "history/update", "interval_adjustment", "meta_claim"]),
    );
    out.insert("gate".into(), json!(GATE_NOTE));
    out.insert("captured".into(), json!(items.len()));
    out.insert("items".into(), Value::Array(items));
    out.insert("decay_initialized".into(), json!(true));
    out.insert("untrusted_items".into(), json!(untrusted_items));
    all_markers.sort();
    out.insert("injection_markers".into(), json!(all_markers));
    out.insert("note".into(), json!(NOTE));
    Ok(Value::Object(out))
}

/// 生产 now()（ingest.py:133 `valid_from or datetime.now()`）：无 chrono 依赖，
/// SystemTime → RFC3339（UTC）。
pub(crate) fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // civil-from-days（Howard Hinnant 算法）
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02}T{h:02}:{m:02}:{s:02}+00:00")
}

/// `unit-capture capture` front door（录制面 + sB3 web 前门）：args[0] = {documents,
/// valid_from?, base_url?, corpus?, llm_gate?, require_dual?, web_face?}。
/// 默认（web_face 缺省 false）= 录制面：stdout 经 [`project`] 投影（D1，既有金标不变）。
/// web_face=true = web 生产前门：不投影（真实 uuid）+ items 带 RoutingResult 摘要。
/// DSN 门控在 mod.rs（同 ingest-domain 形状）。gate/require_dual：显式入参 > env > tuning
/// 默认镜像（见上）。
pub fn run(name: &str, args: &[Value], dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if name != "capture" {
        return Some(crate::units::fail(format!("unknown capture fn: {name}")));
    }
    let Some(dsn) = dsn else {
        return None;
    };
    let p = args.first().cloned().unwrap_or(Value::Null);
    let documents: Vec<Value> = p
        .get("documents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let valid_from = p
        .get("valid_from")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(now_rfc3339);
    let base_url = p
        .get("base_url")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(default_base_url);
    let corpus = p
        .get("corpus")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(default_corpus_path);
    let llm_gate = p
        .get("llm_gate")
        .and_then(Value::as_f64)
        .unwrap_or_else(llm_gate_from_env);
    let require_dual = p
        .get("require_dual")
        .and_then(Value::as_bool)
        .unwrap_or_else(require_dual_from_env);
    let web_face = p.get("web_face").and_then(Value::as_bool).unwrap_or(false);
    let encoder_cfg = p.get("encoder").filter(|v| v.is_object());

    match crate::db::block_on(run_capture(
        dsn, &documents, &valid_from, &base_url, &corpus, llm_gate, require_dual, web_face,
        encoder_cfg,
    )) {
        Ok(out) => {
            let rendered = if web_face { out } else { project(&out) };
            println!("{}", serde_json::to_string_pretty(&rendered).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(e) => Some(crate::units::fail(format!("handler 执行失败：ValueError: {e}"))),
    }
}
