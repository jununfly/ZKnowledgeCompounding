//! sqlx A-path for the node VERSION-CHAIN write slice (dp-driven tk1; ADR-0019 §二
//! 「node 版本链写面」). Mirrors `scripts/zkc_node_save.py` (process-only contract
//! harness) driving `pg.py::PgNodeRepository.save`'s update branch:
//! SELECT … FOR UPDATE → INSERT INTO node_history (tx_to=clock_timestamp()) →
//! UPDATE node (version_seq+1, tx_from=clock_timestamp(), WHERE version_seq=expect),
//! one transaction per save, repeated `times` times.
//!
//! Parity notes:
//!   * The harness does a full-column `save` (pg.py rewrites every column from the
//!     Node dataclass). On the seeded rows that is state-equivalent to setting
//!     title/content only: the harness round-trips every other column through the
//!     dataclass unchanged (real→float→real, interval→timedelta→interval are exact),
//!     so the oracle writes those columns back with their own current values. The
//!     Rust mirror therefore updates only title/content + version_seq/tx_from —
//!     identical final DB state.
//!   * node_history is dump-invisible (dump.sh excludes it), so the write is made
//!     observable the same way the harness does: a follow-up history projection
//!     (version_seq, title) in stdout — the version-chain analogue of the resolve
//!     slice's resolve-then-list composition.
//!   * clock_timestamp() instants never cross the stdout contract (ids + version_seq
//!     only), matching the harness.
//!   * The `WHERE version_seq=$expect` guard is kept even though under FOR UPDATE it
//!     cannot miss (pg.py:148-153), preserving the recorded statement shape.
//! Missing node → `{"error": "ValueError: node <id> not found"}`, exit 1 (harness contract).

use serde_json::{Value, json};
use sqlx::Row;

pub(crate) async fn run_save(dsn: &str, p: &Value) -> Result<Value, String> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = p.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let content = p.get("content").and_then(Value::as_str).map(str::to_string);
    let times = p.get("times").and_then(Value::as_i64).unwrap_or(1).max(1);

    let pool = crate::db::acquire(dsn).await?;

    // Harness guard: missing node → ValueError (recorded-literal).
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM public.node WHERE id = $1::uuid")
            .bind(&node_id)
            .fetch_optional(&pool)
            .await
            .map_err(|e| format!("membership: {e}"))?;
    if exists.is_none() {
        return Err(format!("ValueError: node {node_id} not found"));
    }

    // pg.py::_locked_snapshot + save-update, per save: one transaction
    // (FOR UPDATE → node_history snapshot → OCC UPDATE).
    let mut version_seq: i64 = 1;
    for _ in 0..times {
        let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
        let expect: i64 = sqlx::query_scalar(
            "SELECT version_seq FROM public.node WHERE id = $1::uuid FOR UPDATE",
        )
        .bind(&node_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| format!("lock: {e}"))?;
        // recorded-literal: pg.py:93-107 column list (includes embedding; embedding_4096
        // is the derived column that never enters the bitemporal history).
        sqlx::query(
            "INSERT INTO public.node_history \
                 (id, track, routing_confidence, title, content, valid_from, valid_to, \
                  tx_from, decay_score, review_interval, last_reviewed_at, \
                  attention_signal, created_at, embedding, archived_at, deleted_at, \
                  baseline_interval, interval_source, tx_to, version_seq) \
             SELECT id, track, routing_confidence, title, content, valid_from, valid_to, \
                    tx_from, decay_score, review_interval, last_reviewed_at, \
                    attention_signal, created_at, embedding, archived_at, deleted_at, \
                    baseline_interval, interval_source, clock_timestamp(), version_seq \
             FROM public.node WHERE id = $1::uuid",
        )
        .bind(&node_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| format!("snapshot: {e}"))?;
        // State-equivalent reduced UPDATE (see module notes) keeping the OCC guard and
        // the clock_timestamp() tx_from bump (recorded-literal: pg.py:159-169).
        version_seq = sqlx::query_scalar(
            "UPDATE public.node SET title = $2, content = $3, \
                 version_seq = version_seq + 1, tx_from = clock_timestamp() \
             WHERE id = $1::uuid AND version_seq = $4 \
             RETURNING version_seq",
        )
        .bind(&node_id)
        .bind(&title)
        .bind(&content)
        .bind(expect)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| format!("update: {e}"))?;
        tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    }

    // Observable projection (recorded-literal: harness contract, sorted by version_seq).
    // pg.py::history UNION-ALLs the current node row onto the chain; mirror it so the
    // just-written version is visible in stdout.
    let rows = sqlx::query(
        "SELECT version_seq, title FROM public.node_history WHERE id = $1::uuid \
         UNION ALL \
         SELECT version_seq, title FROM public.node WHERE id = $1::uuid \
         ORDER BY version_seq",
    )
    .bind(&node_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| format!("history: {e}"))?;
    let history: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "version_seq": r.get::<i64, _>("version_seq"),
                "title": r.get::<Option<String>, _>("title"),
            })
        })
        .collect();

    Ok(json!({ "node_id": node_id, "version_seq": version_seq, "history": history }))
}

/// Front-door entry for `unit-node-save` (dp-driven tk1/tk2). `None` DSN → no DB → original.
/// fns: `save` (tk1 version chain) · `decay` / `interval` (tk2 OCC conflict paths,
/// mirroring scripts/zkc_node_save.py --mode decay|interval driving pg.py:331 update_decay /
/// pg.py:362 set_interval with strict version_seq OCC).
pub fn run(name: &str, args: &[Value], dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if !matches!(
        name,
        "save" | "decay" | "interval" | "reviewed" | "read" | "archive" | "embedding"
            | "history" | "bytrack" | "schedulable" | "misc-reads" | "attn-reads"
    ) {
        return Some(crate::units::fail(format!("unknown node-save fn: {name}")));
    }
    let Some(dsn) = dsn else {
        return None;
    };
    let params = args.first().cloned().unwrap_or(Value::Null);
    let res: Result<Value, NsErr> = match name {
        "save" => crate::db::block_on(run_save(dsn, &params)).map_err(NsErr::Plain),
        "decay" => crate::db::block_on(run_decay(dsn, &params)),
        "interval" => crate::db::block_on(run_interval(dsn, &params)),
        "reviewed" => crate::db::block_on(run_reviewed(dsn, &params)),
        "read" => crate::db::block_on(run_read(dsn, &params)),
        "archive" => crate::db::block_on(run_archive(dsn, &params)),
        "embedding" => crate::db::block_on(run_embedding(dsn, &params)),
        "history" => crate::db::block_on(run_history(dsn, &params)),
        "bytrack" => crate::db::block_on(run_bytrack(dsn, &params)),
        "schedulable" => crate::db::block_on(run_schedulable(dsn, &params)),
        "misc-reads" => crate::db::block_on(run_misc_reads(dsn, &params)),
        "attn-reads" => crate::db::block_on(run_attn_reads(dsn, &params)),
        _ => unreachable!("dispatch matched above"),
    };
    match res {
        Ok(out) => {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(NsErr::Plain(e)) => {
            // recorded-literal: the harness prints {"error": …} with indent=2 (exit 1);
            // units::fail's compact form would break byte parity with the recorded oracle.
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "error": e })).unwrap_or_default()
            );
            Some(std::process::ExitCode::from(1))
        }
        Err(NsErr::WithOutput(out, msg)) => {
            // OCC conflict: the harness's projection body (read on the still-open txn)
            // with "error" appended, then exit 1 — the process exit is what rolls back
            // the uncommitted snapshot on the Python side.
            let mut out = out;
            out["error"] = json!(msg);
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::from(1))
        }
    }
}

/// tk2 · strict-OCC light path (pg.py:331 update_decay): no node_history write, no tx_from
/// bump, only decay_score + version_seq+1. `expect_version` present → strict OCC: a missed
/// `AND version_seq=$expect` raises ConcurrentModification (recorded literal, harness
/// prefixes "ConcurrentModification: "). `None` → legacy self-consistent bump.
async fn run_decay(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let decay = p.get("decay").and_then(Value::as_f64).unwrap_or(0.0);
    let expect_version = p.get("expect_version").and_then(Value::as_i64);

    let pool = crate::db::acquire(dsn).await?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM public.node WHERE id = $1::uuid")
            .bind(&node_id)
            .fetch_optional(&pool)
            .await
            .map_err(|e| format!("exists: {e}"))?;
    if exists.is_none() {
        return Err(NsErr::Plain(format!("ValueError: node {node_id} not found")));
    }

    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let _current: i64 = sqlx::query_scalar(
        "SELECT version_seq FROM public.node WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(&node_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| format!("lock: {e}"))?;
    // pg.py:348-353: expect prefers the caller's version when given; the occ clause is
    // appended only in strict mode (recorded-literal).
    let updated: Option<i64> = match expect_version {
        Some(expect) => {
            sqlx::query_scalar(
                "UPDATE public.node SET decay_score = $2::real, version_seq = version_seq + 1 \
                 WHERE id = $1::uuid AND version_seq = $3 RETURNING version_seq",
            )
            .bind(&node_id)
            .bind(decay)
            .bind(expect)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| format!("update: {e}"))?
        }
        None => {
            sqlx::query_scalar(
                "UPDATE public.node SET decay_score = $2::real, version_seq = version_seq + 1 \
                 WHERE id = $1::uuid RETURNING version_seq",
            )
            .bind(&node_id)
            .bind(decay)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| format!("update: {e}"))?
        }
    };
    if expect_version.is_some() && updated.is_none() {
        // pg.py:356-359 raises before commit; the harness's projection SELECTs then run on
        // the SAME still-open transaction (psycopg), so they see the pre-rollback state.
        // Mirror that: project in-tx, then roll back by dropping the tx (recorded-literal).
        let out = projection_tx(&mut tx, &node_id, "decay").await?;
        return Err(NsErr::WithOutput(out, format!(
            "ConcurrentModification: node {node_id} decay 更新版本冲突：期望 version_seq={}",
            expect_version.unwrap()
        )));
    }
    let out = projection_tx(&mut tx, &node_id, "decay").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// tk2 · strict-OCC fact path (pg.py:362 set_interval): _locked_snapshot FIRST (node_history
/// INSERT inside the same tx), then `UPDATE … version_seq+1, tx_from=clock_timestamp()` with
/// the strict guard. On a strict miss the exception aborts before commit → the snapshot is
/// rolled back with it (history_len observable invariant), matching the harness's psycopg
/// process-exit rollback.
async fn run_interval(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let secs = p.get("interval_seconds").and_then(Value::as_i64).unwrap_or(0);
    let source = p
        .get("interval_source")
        .and_then(Value::as_str)
        .unwrap_or("replay")
        .to_string();
    let expect_version = p.get("expect_version").and_then(Value::as_i64);

    let pool = crate::db::acquire(dsn).await?;
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM public.node WHERE id = $1::uuid")
            .bind(&node_id)
            .fetch_optional(&pool)
            .await
            .map_err(|e| format!("exists: {e}"))?;
    if exists.is_none() {
        return Err(NsErr::Plain(format!("ValueError: node {node_id} not found")));
    }

    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let _current: i64 = sqlx::query_scalar(
        "SELECT version_seq FROM public.node WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(&node_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| format!("lock: {e}"))?;
    // recorded-literal snapshot (pg.py:93-107 column list), identical to run_save.
    sqlx::query(
        "INSERT INTO public.node_history \
             (id, track, routing_confidence, title, content, valid_from, valid_to, \
              tx_from, decay_score, review_interval, last_reviewed_at, \
              attention_signal, created_at, embedding, archived_at, deleted_at, \
              baseline_interval, interval_source, tx_to, version_seq) \
         SELECT id, track, routing_confidence, title, content, valid_from, valid_to, \
                tx_from, decay_score, review_interval, last_reviewed_at, \
                attention_signal, created_at, embedding, archived_at, deleted_at, \
                baseline_interval, interval_source, clock_timestamp(), version_seq \
         FROM public.node WHERE id = $1::uuid",
    )
    .bind(&node_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("snapshot: {e}"))?;
    // pg.py:374-381: strict guard only when the caller holds a version; timedelta is
    // materialized as make_interval(secs => …) so the stored interval value is identical.
    let updated: Option<i64> = match expect_version {
        Some(expect) => {
            sqlx::query_scalar(
                "UPDATE public.node SET review_interval = make_interval(secs => $2::int), \
                      interval_source = $3, version_seq = version_seq + 1, \
                      tx_from = clock_timestamp() \
                 WHERE id = $1::uuid AND version_seq = $4 RETURNING version_seq",
            )
            .bind(&node_id)
            .bind(secs as i32)
            .bind(&source)
            .bind(expect)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| format!("update: {e}"))?
        }
        None => {
            sqlx::query_scalar(
                "UPDATE public.node SET review_interval = make_interval(secs => $2::int), \
                      interval_source = $3, version_seq = version_seq + 1, \
                      tx_from = clock_timestamp() \
                 WHERE id = $1::uuid RETURNING version_seq",
            )
            .bind(&node_id)
            .bind(secs as i32)
            .bind(&source)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| format!("update: {e}"))?
        }
    };
    if expect_version.is_some() && updated.is_none() {
        // pg.py:386-389 raises before commit; the harness then projects on the SAME open
        // transaction — seeing the uncommitted snapshot (history_len grows) — before the
        // process exits and psycopg rolls back. Mirror: project in-tx, then drop the tx.
        let out = projection_tx(&mut tx, &node_id, "interval").await?;
        return Err(NsErr::WithOutput(out, format!(
            "ConcurrentModification: node {node_id} interval 设置版本冲突：期望 version_seq={}",
            expect_version.unwrap()
        )));
    }
    let out = projection_tx(&mut tx, &node_id, "interval").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// tk3 · light-path review touch (pg.py:432 mark_reviewed): `last_reviewed_at=at,
/// decay_score=0`, no node_history write, no tx_from bump, no FOR UPDATE, no OCC guard —
/// recorded-literal single UPDATE, repeated `times` times.
async fn run_reviewed(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let at = p
        .get("at")
        .and_then(Value::as_str)
        .unwrap_or("2026-05-01T00:00:00+00")
        .to_string();
    let times = p.get("times").and_then(Value::as_i64).unwrap_or(1).max(1);

    let pool = crate::db::acquire(dsn).await?;
    for _ in 0..times {
        sqlx::query(
            "UPDATE public.node SET last_reviewed_at = $2::timestamptz, decay_score = 0, \
                  version_seq = version_seq + 1 \
             WHERE id = $1::uuid RETURNING version_seq",
        )
        .bind(&node_id)
        .bind(&at)
        .fetch_optional(&pool)
        .await
        .map_err(|e| format!("update: {e}"))?;
    }
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let out = projection_tx(&mut tx, &node_id, "reviewed").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// read-later R2 · light-path read-state write (pg.py:460 mark_read):
/// `reading_state=state, version_seq+1` — no node_history write, no tx_from bump, no
/// FOR UPDATE, no OCC guard, no idempotence guard (repeated `times` bumps version_seq
/// every call, unlike archive). Mirrors the harness `scripts/zkc_node_save.py --mode read`
/// driving `store.nodes.mark_read`. `at` is accepted by pg.py's signature but unused by the
/// SQL (reading progress is not timestamped) → also ignored here.
async fn run_read(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let state = p
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("read")
        .to_string();
    let times = p.get("times").and_then(Value::as_i64).unwrap_or(1).max(1);

    let pool = crate::db::acquire(dsn).await?;
    for _ in 0..times {
        sqlx::query(
            "UPDATE public.node SET reading_state = $2, version_seq = version_seq + 1 \
             WHERE id = $1::uuid RETURNING version_seq",
        )
        .bind(&node_id)
        .bind(&state)
        .fetch_optional(&pool)
        .await
        .map_err(|e| format!("update: {e}"))?;
    }
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let out = projection_tx(&mut tx, &node_id, "read").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// tk3 · light-path archive (pg.py:448): `archived_at=at` with the idempotence guard
/// `AND archived_at IS NULL` — a second call no-ops and does NOT bump version_seq.
/// No history, no tx_from bump, no FOR UPDATE (recorded-literal).
async fn run_archive(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let at = p
        .get("at")
        .and_then(Value::as_str)
        .unwrap_or("2026-05-01T00:00:00+00")
        .to_string();
    let times = p.get("times").and_then(Value::as_i64).unwrap_or(1).max(1);

    let pool = crate::db::acquire(dsn).await?;
    for _ in 0..times {
        sqlx::query(
            "UPDATE public.node SET archived_at = $2::timestamptz, version_seq = version_seq + 1 \
             WHERE id = $1::uuid AND archived_at IS NULL RETURNING version_seq",
        )
        .bind(&node_id)
        .bind(&at)
        .fetch_optional(&pool)
        .await
        .map_err(|e| format!("update: {e}"))?;
    }
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let out = projection_tx(&mut tx, &node_id, "archive").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// tk3 · light-path derived column write (pg.py:281 set_embedding_column): whitelist guard
/// (ValueError literal, pg.py:286), FOR UPDATE + KeyError on missing node (pg.py:296), then
/// `UPDATE SET <column>=$v::vector, version_seq+1` — no history, no tx_from bump, no OCC
/// guard. The vector is the deterministic [lead,1,0,…] shape; it never crosses stdout.
async fn run_embedding(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let column = p.get("column").and_then(Value::as_str).unwrap_or("embedding").to_string();
    let lead = p.get("lead").and_then(Value::as_i64).unwrap_or(9);

    // recorded-literal: pg.py:285-286 raises BEFORE any DB round-trip. Python repr quotes
    // with single quotes — Rust {:?} would emit double quotes and break byte parity.
    if column != "embedding" && column != "embedding_4096" {
        return Err(NsErr::Plain(format!(
            "ValueError: invalid embedding column: '{column}'"
        )));
    }
    let dim: usize = if column == "embedding" { 768 } else { 4096 };
    // recorded-literal: pg.py::_vec_to_sql joins repr(float(x)) — 9.0/1.0/0.0 with the .0
    // suffix, not bare integers (repr(float(9)) == "9.0").
    let mut parts = Vec::with_capacity(dim);
    parts.push(format!("{lead}.0"));
    parts.push("1.0".to_string());
    parts.extend(std::iter::repeat("0.0".to_string()).take(dim - 2));
    let vec = format!("[{}]", parts.join(","));

    let pool = crate::db::acquire(dsn).await?;
    let mut tx = pool.begin().await.map_err(|e| format!("begin: {e}"))?;
    let locked: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM public.node WHERE id = $1::uuid FOR UPDATE",
    )
    .bind(&node_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| format!("lock: {e}"))?;
    if locked.is_none() {
        // recorded-literal: pg.py:296 KeyError; the harness wraps it without repr quoting.
        return Err(NsErr::Plain(format!("KeyError: node not found: {node_id}")));
    }
    // column is whitelist-checked above; recorded-literal statement shape (pg.py:297-301).
    let stmt = format!(
        "UPDATE public.node SET {column} = $2::vector, version_seq = version_seq + 1 \
         WHERE id = $1::uuid RETURNING version_seq"
    );
    sqlx::query(&stmt)
        .bind(&node_id)
        .bind(&vec)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| format!("update: {e}"))?;
    let out = projection_tx(&mut tx, &node_id, "embedding").await?;
    tx.commit().await.map_err(|e| format!("commit: {e}"))?;
    Ok(out)
}

/// rA1 · bitemporal version-chain READ (pg.py:187 history): explicit column list
/// UNION ALL current row, ORDER BY tx_from (recorded-literal). Missing node → empty
/// chain (no error, pg.py semantics). Optional pre-saves go through the same
/// snapshot+OCC transaction as run_save to grow the chain (resolve-then-list analogue).
async fn run_history(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let title = p.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let content = p.get("content").and_then(Value::as_str).map(str::to_string);
    let times = p.get("times").and_then(Value::as_i64).unwrap_or(0).max(0);

    let pool = crate::db::acquire(dsn).await?;
    for _ in 0..times {
        let mut tx = pool.begin().await.map_err(|e| NsErr::Plain(format!("history: {e}")))?;
        let expect: i64 = sqlx::query_scalar(
            "SELECT version_seq FROM public.node WHERE id = $1::uuid FOR UPDATE",
        )
        .bind(&node_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| NsErr::Plain(format!("history: {e}")))?;
        sqlx::query(
            "INSERT INTO public.node_history \
                 (id, track, routing_confidence, title, content, valid_from, valid_to, \
                  tx_from, decay_score, review_interval, last_reviewed_at, \
                  attention_signal, created_at, embedding, archived_at, deleted_at, \
                  baseline_interval, interval_source, tx_to, version_seq) \
             SELECT id, track, routing_confidence, title, content, valid_from, valid_to, \
                    tx_from, decay_score, review_interval, last_reviewed_at, \
                    attention_signal, created_at, embedding, archived_at, deleted_at, \
                    baseline_interval, interval_source, clock_timestamp(), version_seq \
             FROM public.node WHERE id = $1::uuid",
        )
        .bind(&node_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| NsErr::Plain(format!("history: {e}")))?;
        sqlx::query(
            "UPDATE public.node SET title = $2, content = $3, \
                  version_seq = version_seq + 1, tx_from = clock_timestamp() \
             WHERE id = $1::uuid AND version_seq = $4",
        )
        .bind(&node_id)
        .bind(&title)
        .bind(&content)
        .bind(expect)
        .execute(&mut *tx)
        .await
        .map_err(|e| NsErr::Plain(format!("history: {e}")))?;
        tx.commit().await.map_err(|e| NsErr::Plain(format!("history: {e}")))?;
    }
    // recorded-literal read (pg.py:196-204): the UNION's ORDER BY can only reference
    // output columns, so tx_from joins the projection and ORDER BY 3 pins the temporal
    // order; only version_seq/title are fetched (timestamps never cross stdout).
    let rows = sqlx::query(
        "SELECT version_seq, title, tx_from FROM public.node_history WHERE id = $1::uuid \
         UNION ALL \
         SELECT version_seq, title, tx_from FROM public.node WHERE id = $1::uuid \
         ORDER BY 3",
    )
    .bind(&node_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("history: {e}")))?;
    let versions: Vec<(i64, Option<String>)> = rows
        .iter()
        .map(|r| {
            (
                r.get::<i64, _>("version_seq"),
                r.get::<Option<String>, _>("title"),
            )
        })
        .collect();
    let versions: Vec<Value> = versions
        .into_iter()
        .map(|(seq, title)| json!({ "version_seq": seq, "title": title }))
        .collect();
    Ok(json!({
        "node_id": node_id,
        "mode": "history",
        "count": versions.len(),
        "versions": versions,
    }))
}

/// rA1 · list_by_track (pg.py:207): bare SELECT * WHERE track — Python defines no
/// ORDER BY, so the stdout projection sorts ids on BOTH sides before comparing.
async fn run_bytrack(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let track = p.get("track").and_then(Value::as_str).unwrap_or("dynamic").to_string();
    let pool = crate::db::acquire(dsn).await?;
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT id::text FROM public.node WHERE track = $1::track_kind",
    )
    .bind(&track)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("bytrack: {e}")))?;
    let mut ids = rows;
    ids.sort();
    Ok(json!({
        "mode": "bytrack",
        "track": track,
        "count": ids.len(),
        "ids": ids,
    }))
}

/// rA2 · load_schedulable (pg.py:1176-1221, recorded-literal composed query):
/// captured via the two EXISTS probes, per-side edge/context counts, interval days via
/// EXTRACT(epoch)/86400 (mirrors psycopg timedelta.total_seconds()/86400). No ORDER BY
/// in pg.py ⇒ both sides sort by id. decay_score goes through ::text (real-precision).
async fn run_schedulable(dsn: &str, _p: &Value) -> Result<Value, NsErr> {
    let pool = crate::db::acquire(dsn).await?;
    let rows = sqlx::query(
        "SELECT n.id::text AS id, n.track::text AS track, n.title, \
                ( EXISTS(SELECT 1 FROM public.meta_claim m \
                           WHERE m.evidence_refs @> ARRAY[n.id] LIMIT 1) \
                  OR EXISTS(SELECT 1 FROM public.modeling_artifact a \
                              WHERE a.evidence_refs @> ARRAY[n.id] LIMIT 1) \
                ) AS captured, \
                (SELECT count(*) FROM public.edge e WHERE e.src = n.id OR e.dst = n.id) AS conn_count, \
                (SELECT count(*) FROM public.context_member cm \
                   JOIN public.context c ON c.id = cm.context_id \
                   WHERE cm.node_id = n.id AND c.scope = 'self_loop') AS self_loop_count, \
                (SELECT count(*) FROM public.context_member cm \
                   JOIN public.context c ON c.id = cm.context_id \
                   WHERE cm.node_id = n.id AND c.scope = 'higher_dim') AS higher_dim_count, \
                EXTRACT(EPOCH FROM n.review_interval)::float8 / 86400.0 AS interval_days, \
                EXTRACT(EPOCH FROM n.baseline_interval)::float8 / 86400.0 AS baseline_days, \
                n.interval_source, \
                (n.archived_at IS NOT NULL) AS archived, \
                COALESCE(n.decay_score, 0)::text AS decay_score \
         FROM public.node n \
         WHERE n.track = 'dynamic' AND n.archived_at IS NULL AND n.deleted_at IS NULL",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("schedulable: {e}")))?;
    let mut items: Vec<(String, Value)> = rows
        .iter()
        .map(|r| {
            let id: String = r.get("id");
            let item = json!({
                "id": id,
                "track": r.get::<String, _>("track"),
                "title": r.get::<Option<String>, _>("title"),
                "captured": r.get::<bool, _>("captured"),
                "conn_count": r.get::<i64, _>("conn_count"),
                "self_loop_count": r.get::<i64, _>("self_loop_count"),
                "higher_dim_count": r.get::<i64, _>("higher_dim_count"),
                "interval_days": r.get::<Option<f64>, _>("interval_days"),
                "baseline_days": r.get::<Option<f64>, _>("baseline_days"),
                "interval_source": r.get::<Option<String>, _>("interval_source"),
                "archived": r.get::<bool, _>("archived"),
                "decay_score": r
                    .get::<String, _>("decay_score")
                    .parse::<f64>()
                    .unwrap_or(0.0),
            });
            (id, item)
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let items: Vec<Value> = items.into_iter().map(|(_, v)| v).collect();
    Ok(json!({
        "mode": "schedulable",
        "count": items.len(),
        "items": items,
    }))
}

/// rA4 · composite misc read slice: tombstone (full version chain, pg.py:460 — state-
/// equivalent reduced UPDATE like run_save), list_tombstones_before (:477),
/// count_nodes_created_since (:322), citation_counts (:1325, keys sorted),
/// node_citation_count (:1355), append+list audit (:1334/:1376 — audit_count only),
/// last_purge_at (:1363 → has_purge bool; timestamps never cross stdout),
/// discover_higher_dim (:1299, whitelist + ORDER BY distance LIMIT k; sim ::text→f64).
async fn run_misc_reads(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let at = p.get("at").and_then(Value::as_str).unwrap_or("2026-05-01T00:00:00+00");
    let audit_at = p
        .get("at_deleted")
        .and_then(Value::as_str)
        .unwrap_or("2026-06-02T00:00:00+00");
    let cutoff = p
        .get("cutoff")
        .and_then(Value::as_str)
        .unwrap_or("2026-12-01T00:00:00+00");
    let title = p.get("title").and_then(Value::as_str).unwrap_or("").to_string();
    let ttl = p.get("ttl").and_then(Value::as_i64);
    let operator = p.get("operator").and_then(Value::as_str).unwrap_or("sweep").to_string();
    let reason = p.get("reason").and_then(Value::as_str).map(str::to_string);
    let k = p.get("k").and_then(Value::as_i64).unwrap_or(3);
    let column = p
        .get("column")
        .and_then(Value::as_str)
        .unwrap_or("embedding_4096")
        .to_string();
    if column != "embedding" && column != "embedding_4096" {
        return Err(NsErr::Plain(format!(
            "ValueError: invalid embedding column: '{column}'"
        )));
    }

    let pool = crate::db::acquire(dsn).await?;
    // tombstone (pg.py:460-467): no-op when missing or already tombstoned; else version
    // chain (snapshot + full-column save update ⇒ reduced state-equivalent UPDATE).
    {
        let mut tx = pool.begin().await.map_err(|e| NsErr::Plain(format!("begin: {e}")))?;
        let locked: Option<i64> = sqlx::query_scalar(
            "SELECT version_seq FROM public.node \
             WHERE id = $1::uuid AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(&node_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| NsErr::Plain(format!("tomb-lock: {e}")))?;
        if let Some(expect) = locked {
            sqlx::query(
                "INSERT INTO public.node_history \
                     (id, track, routing_confidence, title, content, valid_from, valid_to, \
                      tx_from, decay_score, review_interval, last_reviewed_at, \
                      attention_signal, created_at, embedding, archived_at, deleted_at, \
                      baseline_interval, interval_source, tx_to, version_seq) \
                 SELECT id, track, routing_confidence, title, content, valid_from, valid_to, \
                        tx_from, decay_score, review_interval, last_reviewed_at, \
                        attention_signal, created_at, embedding, archived_at, deleted_at, \
                        baseline_interval, interval_source, clock_timestamp(), version_seq \
                 FROM public.node WHERE id = $1::uuid",
            )
            .bind(&node_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| NsErr::Plain(format!("tomb-snapshot: {e}")))?;
            sqlx::query(
                "UPDATE public.node SET deleted_at = $2::timestamptz, \
                     version_seq = version_seq + 1, tx_from = clock_timestamp() \
                 WHERE id = $1::uuid AND version_seq = $3",
            )
            .bind(&node_id)
            .bind(at)
            .bind(expect)
            .execute(&mut *tx)
            .await
            .map_err(|e| NsErr::Plain(format!("tomb-update: {e}")))?;
            tx.commit().await.map_err(|e| NsErr::Plain(format!("commit: {e}")))?;
        } else {
            tx.commit().await.map_err(|e| NsErr::Plain(format!("commit: {e}")))?;
        }
    }

    let mut tombs: Vec<String> = sqlx::query_scalar(
        "SELECT id::text FROM public.node \
         WHERE deleted_at IS NOT NULL AND deleted_at <= $1::timestamptz",
    )
    .bind(cutoff)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("tombstones: {e}")))?;
    tombs.sort();

    let created_since: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.node WHERE created_at >= $1::timestamptz",
    )
    .bind("2026-01-01T00:00:00+00")
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("created_since: {e}")))?;

    let cc_rows = sqlx::query(
        "SELECT cited_claim_id::text AS cid, count(*) AS n FROM public.citation \
         GROUP BY cited_claim_id",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("citations: {e}")))?;
    let mut cc: Vec<(String, i64)> = cc_rows
        .iter()
        .map(|r| (r.get::<String, _>("cid"), r.get::<i64, _>("n")))
        .collect();
    cc.sort();

    let node_citations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.citation WHERE citing_node_id = $1::uuid",
    )
    .bind(&node_id)
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("node_citations: {e}")))?;

    sqlx::query(
        "INSERT INTO public.node_deletion_audit \
             (node_id, title, tombstoned_at, event_kind, deleted_at, ttl_days, operator, reason) \
         VALUES ($1::uuid, $2, $3::timestamptz, 'purge', $4::timestamptz, $5, $6, $7)",
    )
    .bind(&node_id)
    .bind(&title)
    .bind(at)
    .bind(audit_at)
    .bind(ttl.map(|v| v as i32))
    .bind(&operator)
    .bind(&reason)
    .execute(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("audit: {e}")))?;
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.node_deletion_audit WHERE node_id = $1::uuid",
    )
    .bind(&node_id)
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("audit-list: {e}")))?;

    let has_purge: bool = sqlx::query_scalar(
        "SELECT max(deleted_at) IS NOT NULL FROM public.node_deletion_audit \
         WHERE event_kind = 'purge'",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("last_purge: {e}")))?;

    let nb_rows = sqlx::query(&format!(
        "SELECT n.id::text AS id, n.title, (1 - (n.{column} <=> q.{column}))::text AS sim \
         FROM public.node n, \
              (SELECT {column} FROM public.node WHERE id = $1::uuid) q \
         WHERE n.id <> $1::uuid AND n.{column} IS NOT NULL \
           AND q.{column} IS NOT NULL \
           AND n.archived_at IS NULL AND n.deleted_at IS NULL \
         ORDER BY n.{column} <=> q.{column} \
         LIMIT $2",
    ))
    .bind(&node_id)
    .bind(k as i64)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("discover: {e}")))?;
    let neighbors: Vec<Value> = nb_rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "title": r.get::<Option<String>, _>("title"),
                "sim": r.get::<String, _>("sim").parse::<f64>().unwrap_or(0.0),
            })
        })
        .collect();

    let mut citation_counts = serde_json::Map::new();
    for (cid, n) in cc {
        citation_counts.insert(cid, json!(n));
    }
    Ok(json!({
        "mode": "misc-reads",
        "tombstones": tombs,
        "created_since": created_since,
        "citation_counts": citation_counts,
        "node_citations": node_citations,
        "audit_count": audit_count,
        "has_purge": has_purge,
        "neighbors": neighbors,
    }))
}

/// rA5 · attention/score read slice (pg.py:918-1006 / 1009-1066), composed write+read
/// like the harness `--mode attn-reads`. day fixed 2026-06-01 (always older than
/// current_date-30 ⇒ list_recent is deterministically empty for replay). latency_ms is
/// `real` ⇒ ::text→f64 round-trip; ids created by default are never projected.
async fn run_attn_reads(dsn: &str, p: &Value) -> Result<Value, NsErr> {
    let node_id = p.get("node_id").and_then(Value::as_str).unwrap_or("").to_string();
    let u2 = "00000000-0000-0000-0000-000000000002";
    let day = "2026-06-01";
    let pool = crate::db::acquire(dsn).await?;

    sqlx::query(
        "INSERT INTO public.attention_observation \
             (day, pushed, completed, queue_remaining, labeled_completed) \
         VALUES ($1::date, $2, $3, $4, $5) \
         ON CONFLICT (day) DO UPDATE SET \
             pushed = EXCLUDED.pushed, completed = EXCLUDED.completed, \
             queue_remaining = EXCLUDED.queue_remaining, \
             labeled_completed = EXCLUDED.labeled_completed",
    )
    .bind(day)
    .bind(3i64)
    .bind(2i64)
    .bind(1i64)
    .bind(2i64)
    .execute(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("obs: {e}")))?;

    let obs = sqlx::query(
        "SELECT day::text AS day, pushed, completed, queue_remaining, labeled_completed \
         FROM public.attention_observation WHERE day = $1::date",
    )
    .bind(day)
    .fetch_optional(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("obs-get: {e}")))?;
    let get = obs.map(|r| {
        json!({
            "day": r.get::<String, _>("day"),
            "pushed": r.get::<i32, _>("pushed") as i64,
            "completed": r.get::<i32, _>("completed") as i64,
            "queue_remaining": r.get::<i32, _>("queue_remaining") as i64,
            "labeled_completed": r.get::<i32, _>("labeled_completed") as i64,
        })
    });

    let recent_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.attention_observation \
         WHERE day >= current_date - $1::int",
    )
    .bind(30i32)
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("recent: {e}")))?;

    for (kind, seed) in [("higher_dim", &node_id), ("higher_dim_dismissed", &u2.to_string())] {
        sqlx::query(
            "INSERT INTO public.proposal_log (day, kind, seed_id) VALUES ($1::date, $2, $3::uuid)",
        )
        .bind(day)
        .bind(kind)
        .bind(seed)
        .execute(&pool)
        .await
        .map_err(|e| NsErr::Plain(format!("proposal: {e}")))?;
    }
    let proposals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM public.proposal_log WHERE day = $1::date AND kind = 'higher_dim'",
    )
    .bind(day)
    .fetch_one(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("props: {e}")))?;
    let mut dismissed: Vec<String> = sqlx::query_scalar(
        "SELECT seed_id::text FROM public.proposal_log \
         WHERE day = $1::date AND kind = 'higher_dim_dismissed' AND seed_id IS NOT NULL",
    )
    .bind(day)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("dismissed: {e}")))?;
    dismissed.sort();

    sqlx::query(
        "INSERT INTO public.llm_call_score \
             (operation, node_id, model, latency_ms, parse_ok, attempts, \
              n_claims, n_citations, error, human_verdict) \
         VALUES ($1, $2::uuid, $3, $4::real, $5, $6, $7, $8, NULL, NULL)",
    )
    .bind("distill")
    .bind(&node_id)
    .bind("qwen3:4b")
    .bind(100.5f64)
    .bind(true)
    .bind(1i32)
    .bind(2i32)
    .bind(1i32)
    .execute(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("score: {e}")))?;
    let score_rows = sqlx::query(
        "SELECT operation, model, latency_ms::text AS latency_ms, parse_ok, attempts, \
                n_claims, n_citations \
         FROM public.llm_call_score ORDER BY created_at DESC LIMIT $1",
    )
    .bind(50i64)
    .fetch_all(&pool)
    .await
    .map_err(|e| NsErr::Plain(format!("scores: {e}")))?;
    let scores: Vec<Value> = score_rows
        .iter()
        .map(|r| {
            json!({
                "operation": r.get::<String, _>("operation"),
                "model": r.get::<Option<String>, _>("model"),
                "latency_ms": r.get::<Option<String>, _>("latency_ms")
                    .and_then(|t| t.parse::<f64>().ok()),
                "parse_ok": r.get::<bool, _>("parse_ok"),
                "attempts": r.get::<Option<i32>, _>("attempts").map(i64::from),
                "n_claims": r.get::<Option<i32>, _>("n_claims").map(i64::from),
                "n_citations": r.get::<Option<i32>, _>("n_citations").map(i64::from),
            })
        })
        .collect();

    Ok(json!({
        "mode": "attn-reads",
        "get": get,
        "recent_count": recent_count,
        "proposals": proposals,
        "dismissed": dismissed,
        "scores": scores,
    }))
}

/// Error carrying the pre-rollback projection so run() can print the harness-shaped
/// body (with "error" appended) instead of the bare {"error": …} wrapper.
pub(crate) enum NsErr {
    Plain(String),
    WithOutput(Value, String),
}

impl From<String> for NsErr {
    fn from(e: String) -> Self {
        NsErr::Plain(e)
    }
}

impl From<NsErr> for String {
    fn from(e: NsErr) -> String {
        match e {
            NsErr::Plain(s) => s,
            NsErr::WithOutput(_, s) => s,
        }
    }
}

/// Observable projection shared by decay/interval (recorded-literal: harness `_projection`):
/// current row version/decay/interval_source + node_history row count. Runs INSIDE the
/// caller's transaction — on the conflict path that is the same open txn psycopg projects
/// from (uncommitted snapshot visible).
async fn projection_tx<'a>(
    tx: &mut sqlx::Transaction<'a, sqlx::Postgres>,
    node_id: &str,
    mode: &str,
) -> Result<Value, String> {
    // decay_score goes through ::text then f64 parse — mirroring psycopg's real→str→float
    // round-trip so the JSON number is the same double (the f32→f64 widening would print
    // 0.949999988079071 instead of 0.95; the cross-language real-precision pitfall
    // documented in ADR-0019 §二).
    // read-later R2: `reading_state` is the write's only stdout-observable column
    // (mark_read changes neither decay/archived, and version_seq/reading_state are not
    // dumped by dump.sh). Emitted ONLY for mode=="read" so every other mode's recorded
    // golden stays byte-identical (no churn across the existing app-cases).
    let read_extra = mode == "read";
    let sql = if read_extra {
        "SELECT version_seq, decay_score::text AS decay_score, interval_source, reading_state \
         FROM public.node WHERE id = $1::uuid"
    } else {
        "SELECT version_seq, decay_score::text AS decay_score, interval_source \
         FROM public.node WHERE id = $1::uuid"
    };
    let row = sqlx::query(sql)
        .bind(node_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| format!("projection: {e}"))?;
    // recorded-literal: the harness counts `pg.py::history` rows, which UNION-ALLs the
    // current node row onto the chain (same projection run_save mirrors) — hence +1.
    let history_len: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ( \
             SELECT id FROM public.node_history WHERE id = $1::uuid \
             UNION ALL \
             SELECT id FROM public.node WHERE id = $1::uuid) t",
    )
    .bind(node_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| format!("history_len: {e}"))?;
    let mut out = json!({
        "node_id": node_id,
        "mode": mode,
        "version_seq": row.get::<i64, _>("version_seq"),
        "history_len": history_len,
        "decay_score": row
            .get::<String, _>("decay_score")
            .parse::<f64>()
            .unwrap_or(0.0),
        "interval_source": row.get::<Option<String>, _>("interval_source"),
    });
    if read_extra {
        out["reading_state"] = json!(row.get::<String, _>("reading_state"));
    }
    Ok(out)
}
