//! sqlx A-path for the ORCHESTRATION-WRITE slice (dp-driven tk4; ADR-0019 §二「编排写」).
//! Mirrors `scripts/zkc_node_save.py` --mode assembly|audit|purge driving:
//!   * pg.py:1272 assemble_context (+ revert_assembly :1285): scope validation (ValueError
//!     BEFORE any write), record_transform('context_assembly') → context INSERT
//!     (version_seq=1) → add_member ×N (ON CONFLICT DO UPDATE weight), then revert.
//!     Recorded-literal cascade semantics: context.produced_by REFERENCES transform ON
//!     DELETE CASCADE (0001:139) ⇒ the revert's transform DELETE cascades the context
//!     (and its members), observable via the before/after count projection.
//!   * pg.py:1334 append_deletion_audit: audit INSERT — node_id deliberately has NO FK
//!     (0011:20), so the row outlives the node. Contract projects count/kind/operator.
//!   * pg.py:1371 purge_node → hard_delete :486: bare `DELETE FROM node`, FK CASCADE
//!     clears the related tables; silent no-op on a missing node (no guard).
//! Random UUIDs (transform/context/audit ids) never cross the stdout contract — the
//! projection is counts + literal echo only. Timestamps stay fixed/literal or absent.

use serde_json::{Value, json};
use sqlx::Row;

use super::node_save::NsErr;

pub(crate) async fn run_assembly(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let scope = p.get("scope").and_then(Value::as_str).unwrap_or("self_loop").to_string();
    let title = p.get("title").and_then(Value::as_str).map(str::to_string);
    let weight = p.get("weight").and_then(Value::as_f64).unwrap_or(1.0);
    let node_ids: Vec<String> = p
        .get("node_ids")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    // recorded-literal: pg.py:1275-1276 validates BEFORE record_transform — no writes.
    if scope != "self_loop" && scope != "higher_dim" {
        return Err(NsErr::Plain(format!("ValueError: invalid scope: {scope}")));
    }

    let pool = crate::db::acquire(dsn).await?;
    let (_ctx_id, tid) = assemble(&pool, &scope, &title, weight, &node_ids).await?;

    let before = counts(&pool).await?;
    // pg.py:1285 revert_assembly: count contexts produced by tid, then DELETE transform —
    // the produced_by FK CASCADE removes the context (and members) with it.
    let reverted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.context WHERE produced_by = $1::uuid",
    )
    .bind(&tid)
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("count: {e}")))?;
    sqlx::query("DELETE FROM public.transform WHERE id = $1::uuid")
        .bind(&tid)
        .execute(&pool)
        .await
        .map_err(|e| NsErr::Plain(format!("delete: {e}")))?;
    let after = counts(&pool).await?;

    Ok(json!({
        "mode": "assembly",
        "before": before,
        "reverted": reverted,
        "after": after,
    }))
}

/// Shared assemble_context (pg.py:1272-1283): record_transform → context INSERT
/// (version_seq=1) → add_member ×N (ON CONFLICT DO UPDATE weight). Used by the
/// assembly write case and the rA3 context-read compositions.
async fn assemble(
    pool: &sqlx::PgPool,
    scope: &str,
    title: &Option<String>,
    weight: f64,
    node_ids: &[String],
) -> Result<(String, String), NsErr> {
    // pg.py:1166 record_transform (params is Json(params) jsonb).
    let params = json!({ "scope": scope, "node_ids": node_ids });
    let tid: String = sqlx::query_scalar(
        "INSERT INTO public.transform (kind, params) VALUES ($1, $2::jsonb) RETURNING id::text",
    )
    .bind("context_assembly")
    .bind(serde_json::to_string(&params).unwrap_or_default())
    .fetch_one(pool)
    .await
    .map_err(|e| NsErr::Plain(format!("transform: {e}")))?;
    // pg.py:760 contexts.save INSERT branch (version_seq=1, RETURNING id).
    let ctx_id: String = sqlx::query_scalar(
        "INSERT INTO public.context (scope, label, title, produced_by, version_seq) \
         VALUES ($1::context_scope, $2, $3, $4::uuid, 1) RETURNING id::text",
    )
    .bind(scope)
    .bind(Option::<String>::None)
    .bind(title)
    .bind(&tid)
    .fetch_one(pool)
    .await
    .map_err(|e| NsErr::Plain(format!("context: {e}")))?;
    // pg.py add_member: ON CONFLICT (context_id, node_id) DO UPDATE SET weight.
    for nid in node_ids {
        sqlx::query(
            "INSERT INTO public.context_member (context_id, node_id, weight, produced_by) \
             VALUES ($1::uuid, $2::uuid, $3, $4::uuid) \
             ON CONFLICT (context_id, node_id) DO UPDATE SET weight = EXCLUDED.weight",
        )
        .bind(&ctx_id)
        .bind(nid)
        .bind(weight as f32)
        .bind(&tid)
        .execute(pool)
        .await
        .map_err(|e| NsErr::Plain(format!("member: {e}")))?;
    }
    Ok((ctx_id, tid))
}

/// rA3 · contexts.list_members (pg.py:812) composed with assemble: assemble a context
/// over node_ids, then read its member ids. No ORDER BY in pg.py ⇒ both sides sort.
pub(crate) async fn run_ctx_members(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let scope = p.get("scope").and_then(Value::as_str).unwrap_or("self_loop").to_string();
    let title = p.get("title").and_then(Value::as_str).map(str::to_string);
    let weight = p.get("weight").and_then(Value::as_f64).unwrap_or(1.0);
    let node_ids: Vec<String> = p
        .get("node_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    if scope != "self_loop" && scope != "higher_dim" {
        return Err(NsErr::Plain(format!("ValueError: invalid scope: {scope}")));
    }
    let pool = crate::db::acquire(dsn).await?;
    let (ctx_id, _tid) = assemble(&pool, &scope, &title, weight, &node_ids).await?;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT node_id::text FROM public.context_member WHERE context_id = $1::uuid",
    )
    .bind(&ctx_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("members: {e}")))?;
    let mut members = rows;
    members.sort();
    Ok(json!({
        "mode": "ctx-members",
        "count": members.len(),
        "members": members,
    }))
}

/// rA3 · contexts.list_for_node (pg.py:820) composed with assemble: assemble contexts
/// over node N, then read the contexts joined via context_member. No ORDER BY ⇒ both
/// sides sort by (scope, title). Random ids/produced_by never cross stdout.
pub(crate) async fn run_ctx_for_node(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let scope = p.get("scope").and_then(Value::as_str).unwrap_or("self_loop").to_string();
    let title = p.get("title").and_then(Value::as_str).map(str::to_string);
    if scope != "self_loop" && scope != "higher_dim" {
        return Err(NsErr::Plain(format!("ValueError: invalid scope: {scope}")));
    }
    let pool = crate::db::acquire(dsn).await?;
    assemble(&pool, &scope, &title, 1.0, &[node_id.clone()]).await?;
    let rows = sqlx::query(
        "SELECT c.scope::text AS scope, c.label, c.title, c.version_seq \
         FROM public.context c \
         JOIN public.context_member cm ON cm.context_id = c.id \
         WHERE cm.node_id = $1::uuid",
    )
    .bind(&node_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("for-node: {e}")))?;
    let mut items: Vec<(String, String, Value)> = rows
        .iter()
        .map(|r| {
            let scope: String = r.get("scope");
            let title: Option<String> = r.get("title");
            (
                scope.clone(),
                title.clone().unwrap_or_default(),
                json!({
                    "scope": scope,
                    "label": r.get::<Option<String>, _>("label"),
                    "title": title,
                    "version_seq": r.get::<i64, _>("version_seq"),
                }),
            )
        })
        .collect();
    items.sort_by(|a, b| (a.0.clone(), a.1.clone()).cmp(&(b.0.clone(), b.1.clone())));
    let items: Vec<Value> = items.into_iter().map(|(_, _, v)| v).collect();
    Ok(json!({
        "mode": "ctx-for-node",
        "node_id": node_id,
        "count": items.len(),
        "contexts": items,
    }))
}

pub(crate) async fn run_audit(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = p.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let kind = p.get("kind").and_then(Value::as_str).unwrap_or("purge").to_string();
    let ttl = p.get("ttl").and_then(Value::as_i64);
    let operator = p.get("operator").and_then(Value::as_str).unwrap_or("sweep").to_string();
    let reason = p.get("reason").and_then(Value::as_str).map(str::to_string);
    let at = p.get("at").and_then(Value::as_str).unwrap_or("2026-05-01T00:00:00+00");
    let at_deleted = p
        .get("at_deleted")
        .and_then(Value::as_str)
        .unwrap_or("2026-06-02T00:00:00+00");

    let pool = crate::db::acquire(dsn).await?;
    // recorded-literal: pg.py:1337-1341 column list (node_id has no FK; 0011:20).
    sqlx::query(
        "INSERT INTO public.node_deletion_audit \
             (node_id, title, tombstoned_at, event_kind, deleted_at, ttl_days, operator, reason) \
         VALUES ($1::uuid, $2, $3::timestamptz, $4, $5::timestamptz, $6, $7, $8)",
    )
    .bind(&node_id)
    .bind(&title)
    .bind(at)
    .bind(&kind)
    .bind(at_deleted)
    .bind(ttl.map(|v| v as i32))
    .bind(&operator)
    .bind(&reason)
    .execute(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("audit: {e}")))?;

    // Projection mirrors list_deletion_audit (pg.py:1376) — ORDER BY created_at; the
    // seeded/inserted set is deterministic, so kind/operator arrays are byte-stable.
    let rows = sqlx::query(
        "SELECT event_kind, operator FROM public.node_deletion_audit \
         WHERE node_id = $1::uuid ORDER BY created_at",
    )
    .bind(&node_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("list: {e}")))?;
    Ok(json!({
        "mode": "audit",
        "node_id": node_id,
        "audits": rows.len(),
        "kinds": rows.iter().map(|r| r.get::<String, _>("event_kind")).collect::<Vec<_>>(),
        "operators": rows.iter().map(|r| r.get::<String, _>("operator")).collect::<Vec<_>>(),
    }))
}

pub(crate) async fn run_purge(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let pool = crate::db::acquire(dsn).await?;
    // recorded-literal: hard_delete (pg.py:486) is a bare DELETE — no guard, no audit;
    // missing node is a silent no-op on both sides.
    sqlx::query("DELETE FROM public.node WHERE id = $1::uuid")
        .bind(&node_id)
        .execute(&pool)
        .await
        .map_err(|e| NsErr::Plain(format!("delete: {e}")))?;
    // recorded-literal key order (Python dict insertion: mode/node_id first, then counts).
    let counts = counts(&pool).await?;
    let obj = counts.as_object().expect("counts is an object");
    let mut out = serde_json::Map::new();
    out.insert("mode".to_string(), json!("purge"));
    out.insert("node_id".to_string(), json!(node_id));
    for (k, v) in obj {
        out.insert(k.clone(), v.clone());
    }
    Ok(Value::Object(out))
}

/// The shared count projection (recorded-literal: harness `_counts` — the same seven
/// tables in the same order, so the JSON object keys align byte-for-byte).
async fn counts(pool: &sqlx::PgPool) -> Result<Value, NsErr> {
    let mut out = serde_json::Map::new();
    for t in [
        "context",
        "context_member",
        "transform",
        "node",
        "edge",
        "node_history",
        "node_deletion_audit",
    ] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM public.{t}"))
            .fetch_one(pool)
            .await
            .map_err(|e| NsErr::Plain(format!("count {t}: {e}")))?;
        out.insert(t.to_string(), json!(n));
    }
    Ok(Value::Object(out))
}

/// Front-door entry for `unit-node-orchestrate` (tk4). `None` DSN → no DB → original.
pub fn run(name: &str, args: &[Value], dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if !matches!(name, "assembly" | "audit" | "purge" | "ctx-members" | "ctx-for-node") {
        return Some(crate::units::fail(format!("unknown node-orchestrate fn: {name}")));
    }
    let Some(dsn) = dsn else {
        return None;
    };
    let params = args.first().cloned().unwrap_or(Value::Null);
    let res: Result<Value, NsErr> = match name {
        "assembly" => crate::db::block_on(run_assembly(dsn, &params)),
        "audit" => crate::db::block_on(run_audit(dsn, &params)),
        "ctx-members" => crate::db::block_on(run_ctx_members(dsn, &params)),
        "ctx-for-node" => crate::db::block_on(run_ctx_for_node(dsn, &params)),
        _ => crate::db::block_on(run_purge(dsn, &params)),
    };
    match res {
        Ok(out) => {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(NsErr::Plain(e)) => {
            // recorded-literal: harness prints {"error": …} with indent=2 (exit 1).
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "error": e })).unwrap_or_default()
            );
            Some(std::process::ExitCode::from(1))
        }
        Err(NsErr::WithOutput(out, msg)) => {
            let mut out = out;
            out["error"] = json!(msg);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::from(1))
        }
    }
}
