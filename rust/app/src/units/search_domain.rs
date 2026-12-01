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
