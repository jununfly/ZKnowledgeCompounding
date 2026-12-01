//! sqlx A-path for `ingest_with_routing` (ADR-0021 slice sA3; the composition slice).
//! Mirrors `scripts/zkc_ingest.py --mode ingest`, which drives the production
//! `zkc.ingest.ingest_with_routing` with providers frozen per ADR-0021 §二「provider 出参化」:
//! the routing merge is REUSED verbatim from `routing_domain::run_merge` (sA2, already proven
//! byte-equal to production `route_text`), the LLM/lexical signals arrive as unit parameters,
//! `valid_from` is a fixed literal (no `datetime.now`), and the embedding is a canned vector.
//!
//! sA3 is the only ADR-0021 domain slice with a DB write side effect: it reproduces the two
//! production writes — the fresh-node INSERT (pg.py:112-137 save-insert branch, NOT the
//! already-ported UPDATE branch in node_save.rs) and, only on the VAGUE branch, the
//! review_queue 'classify' enqueue (pg.py:875-888). Both produce a `gen_random_uuid()` id and a
//! `now()` created_at; per the repo-wide convention those random values never cross the contract
//! — the fresh node is kept out of `dump.sh` by its `@@ingest@@` title sentinel (title is not a
//! dumped column, so the 231 existing effects stay byte-identical) and the contract projects only
//! deterministic read-back columns.
//!
//! Parity notes:
//!   * routing_confidence = result.llm_conf (ingest.py:135, NOT result.confidence) and is NULL
//!     iff track == VAGUE; stored `real` (float4), read back `::float8` so both sides widen the
//!     same bits and ryu/`repr` render identically (real precision trap, ADR-0019).
//!   * version_seq BIGINT (migration 0003), count(*) BIGINT → decoded i64 (int4 columns must use
//!     i32; these are int8).
//!   * `require_dual_signal` is not a case parameter: production `ingest_with_routing` calls
//!     `route_text` without it, so it uses tuning.ROUTING_REQUIRE_DUAL_SIGNAL (default true, sA2
//!     DEFAULT_REQUIRE_DUAL). Pinned to "true" so run_merge matches the harness.
//!   * Output key order == harness dict insertion order (serde_json preserve_order).

use serde_json::{Value, json};
use sqlx::Row;

const VAGUE: &str = "unrouted"; // routing.py:40 == ingest VAGUE branch
const DEFAULT_VALID_FROM: &str = "2026-05-01T00:00:00+00:00"; // harness --valid-from default

pub(crate) async fn run_ingest(dsn: &str, p: &Value) -> Result<Value, String> {
    let get = |key: &str| p.get(key).cloned().unwrap_or(Value::Null);

    // —— routing merge: reuse the converged sA2 A-path (routing_domain::run_merge) verbatim,
    //    pinning require_dual to the production default ingest_with_routing relies on ——
    let mut merge_params = p.as_object().cloned().unwrap_or_default();
    merge_params.insert("require_dual".into(), json!("true"));
    let result = super::routing_domain::run_merge(&Value::Object(merge_params))?;

    let track = result
        .get("track")
        .and_then(Value::as_str)
        .unwrap_or(VAGUE)
        .to_string();
    let llm_conf = result.get("llm_conf").and_then(Value::as_f64);
    let aborted = result.get("aborted").and_then(Value::as_str).map(str::to_string);

    let title = get("title").as_str().unwrap_or("").to_string();
    let content = get("content").as_str().map(str::to_string);
    let valid_from = get("valid_from")
        .as_str()
        .unwrap_or(DEFAULT_VALID_FROM)
        .to_string();
    // canned vector: any valid literal — only `embedding IS NOT NULL` is observable, so the
    // element text form never crosses the contract.
    let emb_sql = get("embedding").as_array().filter(|a| !a.is_empty()).map(|a| {
        let parts: Vec<String> = a
            .iter()
            .filter_map(Value::as_f64)
            .map(|x| x.to_string())
            .collect();
        format!("[{}]", parts.join(","))
    });

    let pool = crate::db::acquire(dsn).await?;

    // —— node INSERT (pg.py:112-137 insert branch, reduced to the columns with no default that
    //    affect the read-back projection; id/tx_from/created_at/decay/version_seq/interval_source
    //    fall back to column defaults, matching the recorded version_seq=1 / decay=0) ——
    let rc: Option<f64> = if track != VAGUE { llm_conf } else { None }; // ingest.py:135
    let new_id: String = sqlx::query_scalar(
        "INSERT INTO public.node (track, routing_confidence, title, content, valid_from, embedding) \
         VALUES ($1::track_kind, $2, $3, $4, $5::timestamptz, $6::vector) \
         RETURNING id::text",
    )
    .bind(&track)
    .bind(rc)
    .bind(&title)
    .bind(&content)
    .bind(&valid_from)
    .bind(&emb_sql)
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("node insert: {e}"))?;

    // —— enqueue 'classify' iff VAGUE (ingest.py:138-139; CLASSIFY_ACTION, reason=result.aborted) ——
    if track == VAGUE {
        sqlx::query(
            "INSERT INTO public.review_queue (node_id, action, reason) \
             VALUES ($1::uuid, 'classify', $2)",
        )
        .bind(&new_id)
        .bind(&aborted)
        .execute(&pool)
        .await
        .map_err(|e| format!("enqueue: {e}"))?;
    }

    // —— write-then-read projection (deterministic columns only; no id / no timestamps) ——
    let row = sqlx::query(
        "SELECT track::text AS track, routing_confidence::float8 AS rc, decay_score::float8 AS decay, \
                version_seq, title, content, (embedding IS NOT NULL) AS emb_present, \
                (valid_from = $2::timestamptz) AS vf_match \
         FROM public.node WHERE id = $1::uuid",
    )
    .bind(&new_id)
    .bind(&valid_from)
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("node read: {e}"))?;

    let queued = sqlx::query(
        "SELECT count(*) AS c, min(action) AS action, min(reason) AS reason \
         FROM public.review_queue WHERE node_id = $1::uuid AND resolved = false",
    )
    .bind(&new_id)
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("rq read: {e}"))?;

    let node_view = json!({
        "track": row.get::<String, _>("track"),
        "routing_confidence": row.get::<Option<f64>, _>("rc"),
        "decay_score": row.get::<f64, _>("decay"),
        "version_seq": row.get::<i64, _>("version_seq"),
        "title": row.get::<String, _>("title"),
        "content": row.get::<Option<String>, _>("content"),
        "embedding_present": row.get::<bool, _>("emb_present"),
        "valid_from_matches": row.get::<bool, _>("vf_match"),
    });
    let queued_view = json!({
        "open_count": queued.get::<i64, _>("c"),
        "action": queued.get::<Option<String>, _>("action"),
        "reason": queued.get::<Option<String>, _>("reason"),
    });

    Ok(json!({ "result": result, "node": node_view, "queued": queued_view }))
}

/// Front-door for `unit-ingest-domain` (sA3). `None` DSN → no DB → harness fallback (mod.rs wires
/// RUST_ANYTHING_UNIT_INGEST_DOMAIN / DSN-missing to zkc_ingest.py).
pub fn run(name: &str, args: &[Value], dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if name != "ingest" {
        return Some(crate::units::fail(format!("unknown ingest-domain fn: {name}")));
    }
    let Some(dsn) = dsn else {
        return None;
    };
    let params = args.first().cloned().unwrap_or(Value::Null);
    match crate::db::block_on(run_ingest(dsn, &params)) {
        Ok(out) => {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(e) => Some(crate::units::fail(e)),
    }
}
