//! sqlx A-path for the search DUAL-PATH MERGE (ADR-0021 slice sA1; dp-driven G/domain work).
//! Mirrors `scripts/zkc_search.py --mode merge`, which drives the production
//! `zkc.search.search(store, encoder=canned)` with the provider seam frozen per ADR-0021:
//! the embedding vector (or the canned EncoderError message) arrives as a unit PARAMETER —
//! the provider itself is never ported and never runs here.
//!
//! Merge semantics reproduced from search.py:53-86:
//!   structured hits first (search_sql::run_query, the already-converged A-path),
//!   then embedding candidates (pgvector `<=>` top-k over the whitelisted column,
//!   full node columns) appended in DB order, deduped against structured ids.
//!   Degraded path: canned failure ⇒ degraded=true + degrade_reason literal, no
//!   candidates, no exception (availability-over-completeness, R18).
//!   encoder absent ⇒ embedding branch skipped entirely (q non-empty but no provider).
//! sim = round(1 - distance, 4) — the harness rounds identically (既有 run_embedding 口径).

use serde_json::{Map, Value, json};
use sqlx::Row;

use super::search_sql::{SELECT_COLS, as_num};

pub(crate) async fn run_merge(dsn: &str, p: &Value) -> Result<Value, String> {
    let get = |key: &str| p.get(key).cloned().unwrap_or(Value::Null);
    let q = get("q").as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let encoder_fail = get("encoder_fail").as_str().map(str::to_string);
    let encoder_vector: Option<Vec<String>> = get("encoder_vector").as_array().map(|a| {
        a.iter()
            .filter_map(as_num)
            .map(|x| x.to_string())
            .collect()
    });

    // structured path (reuses the converged search_sql A-path contract verbatim)
    let mut hits: Vec<Value> = super::search_sql::run_query(dsn, p).await?;
    let structured_count = hits.len();
    let mut seen: Vec<String> = hits
        .iter()
        .map(|h| h.get("id").and_then(Value::as_str).unwrap_or_default().to_string())
        .collect();

    let mut degraded = false;
    let mut degrade_reason: Option<String> = None;
    let mut emb_count = 0usize;

    if q.is_some() {
        if let Some(msg) = encoder_fail {
            // canned EncoderError (search.py:69-72): degrade, never raise.
            degraded = true;
            degrade_reason = Some(msg);
        } else if let Some(parts) = encoder_vector {
            let column = match p.get("column").and_then(Value::as_str) {
                Some(c @ ("embedding" | "embedding_4096")) => c.to_string(), // EMBEDDING_COLUMNS whitelist
                _ => {
                    let shown = p.get("column").and_then(Value::as_str).unwrap_or_default();
                    return Err(format!("invalid embedding column: '{shown}'"));
                }
            };
            let vsql = format!("[{}]", parts.join(","));
            let include_archived = get("include_archived").as_bool().unwrap_or(false);
            let arch = if include_archived { "" } else { "AND archived_at IS NULL" };
            let k = get("k").as_f64().unwrap_or(1.0).max(1.0) as i64;
            // pg.py search_by_embedding + _row_to_node full columns, merge-order stable:
            // ORDER BY distance (sim desc), sim rounded to 4 like the harness.
            let sql = format!(
                "SELECT {SELECT_COLS}, round((1 - ({column} <=> $1::vector))::numeric, 4)::float8 AS sim \
                 FROM public.node WHERE {column} IS NOT NULL AND deleted_at IS NULL {arch} \
                 ORDER BY {column} <=> $1::vector LIMIT $2"
            );
            let pool = crate::db::acquire(dsn).await?;
            let rows = sqlx::query(&sql)
                .bind(&vsql)
                .bind(k)
                .fetch_all(&pool)
                .await
                .map_err(|e| format!("embedding query: {e}"))?;
            for r in rows {
                let id: String = r.get("id");
                if seen.iter().any(|s| s == &id) {
                    continue; // dedup against structured AND earlier candidates (seen grows)
                }
                seen.push(id.clone());
                let mut o = Map::new();
                o.insert("id".into(), json!(id));
                o.insert("title".into(), json!(r.get::<Option<String>, _>("title")));
                o.insert("content".into(), json!(r.get::<Option<String>, _>("content")));
                o.insert("track".into(), json!(r.get::<Option<String>, _>("track")));
                o.insert("decay_score".into(), json!(r.get::<f64, _>("decay")));
                o.insert("created_at".into(), json!(r.get::<Option<String>, _>("created_at")));
                o.insert("source".into(), json!("embedding"));
                o.insert("sim".into(), json!(r.get::<f64, _>("sim")));
                hits.push(Value::Object(o));
                emb_count += 1;
            }
        }
        // encoder absent (both None): embedding branch skipped, degraded stays false —
        // matches search.py: `if q and encoder is not None`.
    }

    Ok(json!({
        "hits": hits,
        "structured_count": structured_count,
        "embedding_count": emb_count,
        "degraded": degraded,
        "degrade_reason": degrade_reason,
    }))
}

/// Front-door for `unit-search-domain` (sA1). `None` DSN → no DB → harness fallback
/// (mod.rs wires RUST_ANYTHING_UNIT_SEARCH_DOMAIN / DSN-missing to zkc_search.py).
pub fn run(name: &str, args: &[Value], dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if name != "merge" {
        return Some(crate::units::fail(format!("unknown search-domain fn: {name}")));
    }
    let Some(dsn) = dsn else {
        return None;
    };
    let params = args.first().cloned().unwrap_or(Value::Null);
    match crate::db::block_on(run_merge(dsn, &params)) {
        Ok(out) => {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(e) => Some(crate::units::fail(e)),
    }
}

// ── sB1a (ADR-0022 §四): MCP `zkc_query` transport surface, single truth source ──────────
// Both the real MCP stdio server (mcp_stdio.rs) and the recorded unit front door
// (search_sql.rs::run "query") go through the two functions below — the transport
// can no longer diverge from the recorded A-path.

/// `private_claims` denial: precedes ANY DB access, mirroring `handlers.py:69-73`
/// (the guard runs before `store_provider()`). Body keys/order are the query-5
/// golden; reason string is recorded-literal. Audit is NOT a wire surface here:
/// the production Python server wires no audit_sink, so `_emit(None,…)` is a no-op
/// (`handlers.py:27-33`) — the denial body is the whole contract.
pub(crate) fn mcp_query_denial(p: &Value) -> Option<Value> {
    let scope = p.get("scope").and_then(Value::as_str).unwrap_or("public");
    if scope != "private_claims" {
        return None;
    }
    Some(json!({
        "denied": true, "items": [], "scope": scope,
        "reason": "私人 claim 默认脱敏；未获显式授权不返回隐私字段", // recorded-literal: handlers.py
    }))
}

/// `zkc_query` handler payload: semantic authority = `run_merge` NO-ENCODER branch
/// (encoder absent ⇒ embedding skipped, degraded=false — exactly `search.py:63` and
/// the `zkc_query.py` 刻意约束), then the MCP projection layer:
/// - `limit` defaults to 20 (handler contract `arguments.get("limit", 20)`; merge/run_query
///   default 50 is the DOMAIN contract — the wrapper owns the surface default),
///   pre-clamped like `pg.py:232` `max(1, int(limit))`;
/// - items: node_id/title/track from hits, but decay_score round-3 and evidence_refs are
///   RE-PROJECTED FROM THE RAW COLUMN (never from the hits' round-4 rendering — double
///   rounding would diverge on e.g. 0.1234567f32); refs subquery text is the sA-era
///   `run_mcp_query` recorded-literal;
/// - envelope order items,count,scope,degraded,privacy (serde Map is insertion-ordered:
///   the goldens start with node_id, not alphabetically).
pub(crate) async fn mcp_query(dsn: &str, p: &Value) -> Result<Value, String> {
    let limit = p
        .get("limit")
        .and_then(Value::as_f64)
        .map(|x| json!(x.max(1.0) as i64))
        .unwrap_or(json!(20)); // recorded-literal: handlers.py limit default
    // sB1b wire (ADR-0022 §四 sB1b): embedding recall is OPT-IN via the `encoder` argument, so
    // the sB1a goldens (no `encoder` key) keep running the exact structured-only path — the
    // existing 8 `unit-mcp-query-*` cases stay byte-identical (§四 sB1a 「既有项逐字节不变」).
    // When present, the Open-1(b) transport supplies `encoder_vector`/`encoder_fail` into the
    // SAME `run_merge` embedding branch (只供数据、不动胶合 — context-sB1.md §41). The transport
    // itself degrades on failure (③), surfacing as `degraded=true` in the MCP envelope; the
    // dedicated `RUST_ANYTHING_MCP_ENCODER=off` valve退「无 encoder 结构化单路」(decision ④) even
    // when an `encoder` argument is present.
    let mut merge_obj = json!({
        "q": p.get("query").cloned().unwrap_or(Value::Null),
        "limit": limit,
        "include_archived": false,
    });
    let encoder_off = std::env::var("RUST_ANYTHING_MCP_ENCODER")
        .is_ok_and(|v| matches!(v.as_str(), "off" | "original" | "0"));
    if !encoder_off
        && let Some(cfg) = p.get("encoder").filter(|v| v.is_object())
        && let Some(text) = p.get("query").and_then(Value::as_str).filter(|s| !s.is_empty())
    {
        let base_url = cfg
            .get("base_url")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| std::env::var("ZKC_OLLAMA_URL").ok())
            .unwrap_or_else(|| "http://localhost:11434".to_string());
        let model = cfg.get("model").and_then(Value::as_str).unwrap_or("nomic-embed-text");
        let dim = cfg.get("dim").and_then(Value::as_f64).unwrap_or(768.0).max(0.0) as usize;
        let timeout = cfg.get("timeout").and_then(Value::as_f64).unwrap_or(60.0);
        match super::encoder_transport::embed_once(&base_url, text, model, dim, timeout).await {
            Ok(vector) => merge_obj["encoder_vector"] = json!(vector),
            Err(msg) => merge_obj["encoder_fail"] = json!(msg),
        }
        // column whitelist + candidate cap live in run_merge (whitelist-guarded); k default 1.0
        // keeps the structured-only parity when unset, matching the sA1 merge contract.
        merge_obj["column"] = cfg.get("column").cloned().unwrap_or(json!("embedding"));
        merge_obj["k"] = cfg.get("k").cloned().unwrap_or(json!(1.0));
    }
    let merged = run_merge(dsn, &merge_obj).await?;
    let hits = merged.get("hits").and_then(Value::as_array).cloned().unwrap_or_default();
    let degraded = merged.get("degraded").cloned().unwrap_or(json!(false));

    let ids: Vec<String> = hits
        .iter()
        .filter_map(|h| h.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut proj: Vec<(String, f64, Vec<String>)> = Vec::new();
    if !ids.is_empty() {
        let pool = crate::db::acquire(dsn).await?;
        let rows = sqlx::query(
            "SELECT id::text AS node_id, round(COALESCE(decay_score, 0)::numeric, 3)::float8 AS decay, \
             ARRAY(SELECT DISTINCT e FROM (SELECT unnest(mc.evidence_refs::text[]) AS e \
                   FROM public.meta_claim mc WHERE n.id = ANY(mc.evidence_refs)) t ORDER BY e) AS refs \
             FROM public.node n WHERE n.id::text = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(&pool)
        .await
        .map_err(|e| format!("mcp query projection: {e}"))?;
        proj = rows
            .iter()
            .map(|r| {
                (
                    r.get::<String, _>("node_id"),
                    r.get::<f64, _>("decay"),
                    r.get::<Vec<String>, _>("refs"),
                )
            })
            .collect();
    }

    let items: Vec<Value> = hits
        .iter()
        .map(|h| {
            let id = h.get("id").and_then(Value::as_str).unwrap_or_default();
            let (decay, refs) = proj
                .iter()
                .find(|(k, ..)| k == id)
                .map(|(_, d, r)| (*d, r.clone()))
                .unwrap_or((0.0, Vec::new()));
            let mut o = Map::new();
            o.insert("node_id".into(), json!(id));
            o.insert("title".into(), h.get("title").cloned().unwrap_or(Value::Null));
            o.insert("track".into(), h.get("track").cloned().unwrap_or(Value::Null));
            o.insert("decay_score".into(), json!(decay));
            o.insert("source".into(), h.get("source").cloned().unwrap_or_else(|| json!("structured")));
            o.insert("evidence_refs".into(), json!(refs));
            Value::Object(o)
        })
        .collect();

    Ok(json!({
        "items": items,
        "count": items.len(),
        "scope": p.get("scope").and_then(Value::as_str).unwrap_or("public"),
        "degraded": degraded,
        "privacy": "node.content / meta_claim.statement 不出现在响应体", // recorded-literal: handlers.py
    }))
}
