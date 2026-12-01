//! Shared storage-access runtime + connection pool (ADR-0019 §二「连接模型」前置，dp-driven tk0).
//!
//! sqlx `PgPool` is bound to the tokio runtime that created it, so sharing pools also
//! requires sharing the runtime: every PG entry point must drive its futures through
//! [`block_on`] on this module's single current-thread runtime and borrow its
//! per-DSN cached pool via [`acquire`]. Pools are cached for the process lifetime —
//! callers must NOT `close()` them (the previous per-query `max_connections(1)`
//! build/connect/close pattern could not carry multi-statement transactions and is
//! what gated the node version-chain write path).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
static POOLS: OnceLock<Mutex<HashMap<String, PgPool>>> = OnceLock::new();

fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("shared tokio runtime")
    })
}

/// Drive `fut` on the shared runtime. All DB access goes through here so a cached
/// pool is never polled from a foreign runtime.
pub(crate) fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    runtime().block_on(fut)
}

/// Borrow the shared pool for `dsn` (created and cached on first use). Must be
/// awaited on the shared runtime (i.e. inside [`block_on`]).
pub(crate) async fn acquire(dsn: &str) -> Result<PgPool, String> {
    let map = POOLS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map.lock()
        && let Some(p) = guard.get(dsn)
    {
        return Ok(p.clone()); // PgPool is an Arc handle; clone shares the same pool
    }
    let p = PgPoolOptions::new()
        .max_connections(4)
        .connect(dsn)
        .await
        .map_err(|e| format!("connect: {e}"))?;
    if let Ok(mut guard) = map.lock() {
        // Re-check under the lock: a concurrent caller may have inserted first; the
        // losing pool is dropped (harmless — no connection was leased yet).
        guard.entry(dsn.to_string()).or_insert(p.clone());
    }
    Ok(p)
}
