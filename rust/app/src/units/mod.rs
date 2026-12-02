//! Wiring for the `metrics-snapshot` front door plus fifteen library-unit commands.
//!
//! Hand-merged after `rust-anything app wire`: the generated `mod.rs` is rewritten
//! on every wire and drops `metrics_report`, so the wire-generated glue modules
//! are kept here together with the hand-written metrics route. The wire command
//! was still run for each unit; it supplied the Cargo dependencies,
//! `rust-anything.json` unit records and the kill-switch names.
//!
//! Kill switch: `RUST_ANYTHING_UNIT_<UNIT>=original` sends a unit to the Python
//! original through `oracle.py` (a process-only adapter, not production code).

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use clap::ArgMatches;
use serde_json::{Value, json};

mod artifact_shaping;
pub(crate) mod capture_domain;
mod capture_lexical;
mod capture_profile;
pub(crate) mod capture_transport;
mod cross_source;
mod distill_parse;
mod encoder_transport;
mod ingest_domain;
mod injection_detection;
mod mcp_exposure;
mod metrics_report;
mod node_save;
mod orchestrate;
pub(crate) mod search_domain;
mod operator_guard;
mod percentile;
mod routing_domain;
mod r14_judgment;
mod review_gate;
mod schedule_render;
mod search_embedding;
pub(crate) mod search_sql;
mod search_structured;
mod telemetry_validation;
mod zkc_context_pure;
mod zkc_expiry_pure;
mod zkc_faithfulness_rubric;
mod zkc_routing_tfidf;
mod zkc_scheduling_interval;
mod zkc_transport;

fn sent_to_original(unit: &str) -> bool {
    std::env::var(format!("RUST_ANYTHING_UNIT_{unit}")).is_ok_and(|v| v == "original")
}

/// Parse the uniform library-unit protocol: `<fn> <json-array>`. The raw JSON
/// text is preserved so the kill switch can hand it to the Python oracle.
fn unit_args(matches: &ArgMatches) -> Result<(String, String, Vec<Value>), ExitCode> {
    let raw: Vec<String> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    if raw.len() != 2 {
        return Err(fail("usage: <fn> <json-array>"));
    }
    let args: Vec<Value> =
        serde_json::from_str(&raw[1]).map_err(|e| fail(format!("invalid JSON arguments: {e}")))?;
    Ok((raw[0].clone(), raw[1].clone(), args))
}

pub(crate) fn fail(message: impl AsRef<str>) -> ExitCode {
    println!("{}", json!({ "error": message.as_ref() }));
    ExitCode::from(1)
}

pub(crate) fn emit(result: Result<Value, String>) -> ExitCode {
    match result {
        Ok(value) => {
            println!("{}", json!({ "ok": value }));
            ExitCode::SUCCESS
        }
        Err(message) => fail(message),
    }
}

pub(crate) fn arg_value(values: &[Value], index: usize) -> Result<Value, ExitCode> {
    values
        .get(index)
        .cloned()
        .ok_or_else(|| fail(format!("arg {index}: missing")))
}

pub(crate) fn arg_str(values: &[Value], index: usize) -> Result<String, ExitCode> {
    values
        .get(index)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| fail(format!("arg {index}: expected string")))
}

pub(crate) fn arg_i64(values: &[Value], index: usize) -> Result<i64, ExitCode> {
    values
        .get(index)
        .and_then(Value::as_i64)
        .ok_or_else(|| fail(format!("arg {index}: expected integer")))
}

pub(crate) fn arg_f64(values: &[Value], index: usize) -> Result<f64, ExitCode> {
    values
        .get(index)
        .and_then(Value::as_f64)
        .ok_or_else(|| fail(format!("arg {index}: expected number")))
}

pub(crate) fn arg_strings(values: &[Value], index: usize) -> Result<Vec<String>, ExitCode> {
    let array = values
        .get(index)
        .and_then(Value::as_array)
        .ok_or_else(|| fail(format!("arg {index}: expected array of strings")))?;
    array
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| fail(format!("arg {index}: expected array of strings")))
        })
        .collect()
}

pub(crate) fn arg_values(values: &[Value], index: usize) -> Result<Vec<Value>, ExitCode> {
    values
        .get(index)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| fail(format!("arg {index}: expected array")))
}

fn original_unit(unit: &str, name: &str, raw: &str) -> ExitCode {
    let oracle = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("oracle.py");
    match Command::new("python3")
        .arg(oracle)
        .arg(unit)
        .arg(name)
        .arg(raw)
        .status()
    {
        Ok(status) => ExitCode::from((status.code().unwrap_or(1) & 0xff) as u8),
        Err(e) => fail(format!("cannot run Python oracle: {e}")),
    }
}

/// Kill-switch / DSN-fallback route for the DB write-surface units (dp-driven tk1–tk4;
/// ADR-0019 §四4). The Python contract harness `scripts/zkc_node_save.py` IS the original
/// for these units (it drives the production `pg.py` oracle), and its flags mirror the
/// JSON keys 1:1 (snake_case → kebab flag; `node_ids` array → comma-joined `--node-ids`).
/// `original::run` cannot serve these units: its recorded command is
/// `metrics_snapshot.py`, which does not accept unit argv.
fn harness_fallback(script: &str, mode: &str, args: &[Value]) -> ExitCode {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Interpreter resolution mirrors the repo's `make test PY=.venv-zkc/bin/python`
    // convention: the repo venv (which carries psycopg + the src-layout package),
    // overridable for deployments via RUST_ANYTHING_PYTHON.
    let python = std::env::var_os("RUST_ANYTHING_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let venv = root.join(".venv-zkc/bin/python");
            if venv.exists() {
                venv
            } else {
                PathBuf::from("python3")
            }
        });
    let mut cmd = Command::new(python);
    // src layout: repo root alone does not expose the `zkc` package; the interpreter the
    // harness normally runs under (venv editable install) gets it from PYTHONPATH.
    cmd.env("PYTHONPATH", root.join("src"));
    cmd.arg(root.join(script)).arg("--mode").arg(mode);
    if let Some(Value::Object(map)) = args.first() {
        for (key, value) in map {
            match value {
                Value::Null => {}
                // store_true style flags (e.g. zkc_search.py --include-archived):
                // present only when true.
                Value::Bool(b) => {
                    if *b {
                        cmd.arg(format!("--{}", key.replace('_', "-")));
                    }
                }
                Value::Array(items) => {
                    let val = if items.iter().any(|i| !i.is_string()) {
                        // numeric arrays (canned vectors) are JSON payloads for the flag
                        serde_json::to_string(value).unwrap_or_default()
                    } else {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    };
                    cmd.arg(format!("--{}", key.replace('_', "-"))).arg(val);
                }
                other => {
                    let s = match other {
                        Value::String(s) => s.clone(),
                        v => v.to_string(),
                    };
                    cmd.arg(format!("--{}", key.replace('_', "-"))).arg(s);
                }
            }
        }
    }
    match cmd.status() {
        Ok(status) => ExitCode::from((status.code().unwrap_or(1) & 0xff) as u8),
        Err(e) => fail(format!("cannot run Python harness: {e}")),
    }
}

pub fn dispatch(command: &str, matches: &ArgMatches) -> Option<ExitCode> {
    match command {
        "unit-transport" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_TRANSPORT") {
                Some(original_unit("transport", &name, &raw))
            } else {
                Some(zkc_transport::run(&name, &args))
            }
        }
        "unit-context" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_CONTEXT_PURE") {
                Some(original_unit("context", &name, &raw))
            } else {
                Some(zkc_context_pure::run(&name, &args))
            }
        }
        "unit-expiry" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_EXPIRY_PURE") {
                Some(original_unit("expiry", &name, &raw))
            } else {
                Some(zkc_expiry_pure::run(&name, &args))
            }
        }
        "unit-scheduling" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_SCHEDULING_INTERVAL") {
                Some(original_unit("scheduling", &name, &raw))
            } else {
                Some(zkc_scheduling_interval::run(&name, &args))
            }
        }
        "unit-faithfulness" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_FAITHFULNESS_RUBRIC") {
                Some(original_unit("faithfulness", &name, &raw))
            } else {
                Some(zkc_faithfulness_rubric::run(&name, &args))
            }
        }
        "unit-routing" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ZKC_ROUTING_TFIDF") {
                Some(original_unit("routing", &name, &raw))
            } else {
                Some(zkc_routing_tfidf::run(&name, &args))
            }
        }
        "unit-cross-source" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("CROSS_SOURCE") {
                Some(original_unit("cross-source", &name, &raw))
            } else {
                Some(cross_source::run(&name, &args))
            }
        }
        "unit-distill" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("DISTILL_PARSE") {
                Some(original_unit("distill", &name, &raw))
            } else {
                Some(distill_parse::run(&name, &args))
            }
        }
        "unit-r14" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("R14_JUDGMENT") {
                Some(original_unit("r14", &name, &raw))
            } else {
                Some(r14_judgment::run(&name, &args))
            }
        }
        "unit-artifact-shaping" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ARTIFACT_SHAPING") {
                Some(original_unit("artifact-shaping", &name, &raw))
            } else {
                Some(artifact_shaping::run(&name, &args))
            }
        }
        "unit-injection" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("INJECTION_DETECTION") {
                Some(original_unit("injection", &name, &raw))
            } else {
                Some(injection_detection::run(&name, &args))
            }
        }
        "unit-percentile" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("PERCENTILE") {
                Some(original_unit("percentile", &name, &raw))
            } else {
                Some(percentile::run(&name, &args))
            }
        }
        "unit-operator-guard" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("OPERATOR_GUARD") {
                Some(original_unit("operator-guard", &name, &raw))
            } else {
                Some(operator_guard::run(&name, &args))
            }
        }
        "unit-telemetry-validation" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("TELEMETRY_VALIDATION") {
                Some(original_unit("telemetry-validation", &name, &raw))
            } else {
                Some(telemetry_validation::run(&name, &args))
            }
        }
        "unit-schedule-render" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("SCHEDULE_RENDER") {
                Some(original_unit("schedule-render", &name, &raw))
            } else {
                Some(schedule_render::run(&name, &args))
            }
        }
        "unit-review-gate" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("REVIEW_GATE") {
                Some(original_unit("review-gate", &name, &raw))
            } else {
                Some(review_gate::run(&name, &args))
            }
        }
        "unit-capture-profile" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("CAPTURE_PROFILE") {
                Some(original_unit("capture-profile", &name, &raw))
            } else {
                Some(capture_profile::run(&name, &args))
            }
        }
        "unit-mcp-exposure" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("MCP_EXPOSURE") {
                Some(original_unit("mcp-exposure", &name, &raw))
            } else {
                Some(mcp_exposure::run(&name, &args))
            }
        }
        "unit-search-embedding" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("SEARCH_EMBEDDING") {
                Some(original_unit("search-embedding", &name, &raw))
            } else {
                Some(search_embedding::run(&name, &args))
            }
        }
        "unit-search-structured" => {
            let (name, raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("SEARCH_STRUCTURED") {
                Some(original_unit("search-structured", &name, &raw))
            } else {
                Some(search_structured::run(&name, &args))
            }
        }
        "unit-search-sql" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            search_sql::run(&name, &args, dsn.as_deref())
        }
        "unit-mcp-query" => {
            let (_name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            // sB1a (ADR-0022 §四): kill switch / DSN fallback as the node-save pattern —
            // the Python contract harness scripts/zkc_query.py IS this unit's original.
            if sent_to_original("MCP_QUERY") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_query.py", "query", &args));
            }
            search_sql::run("query", &args, dsn.as_deref())
        }
        "unit-mcp-rqlist" => {
            let (_name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            search_sql::run("list", &args, dsn.as_deref())
        }
        "unit-mcp-schedue" => {
            let (_name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            search_sql::run("due", &args, dsn.as_deref())
        }
        "unit-mcp-resolve" => {
            let (_name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            search_sql::run("resolve", &args, dsn.as_deref())
        }
        "unit-node-save" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            if sent_to_original("NODE_SAVE") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_node_save.py", &name, &args));
            }
            node_save::run(&name, &args, dsn.as_deref())
        }
        "unit-node-orchestrate" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            if sent_to_original("NODE_ORCHESTRATE") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_node_save.py", &name, &args));
            }
            orchestrate::run(&name, &args, dsn.as_deref())
        }
        "unit-search-domain" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            if sent_to_original("SEARCH_DOMAIN") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_search.py", &name, &args));
            }
            search_domain::run(&name, &args, dsn.as_deref())
        }
        // sA2 (ADR-0021): routing dual-signal merge. `route_text` is pure — no DB, so there is
        // no `dsn.is_none()` fallback. Only the kill switch leaves Rust (to zkc_routing.py).
        // `routing_domain::run` always answers for a known fn → replay keeps fallback at 0%.
        "unit-routing-domain" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ROUTING_DOMAIN") {
                return Some(harness_fallback("scripts/zkc_routing.py", &name, &args));
            }
            routing_domain::run(&name, &args, None)
        }
        // sA3 (ADR-0021): ingest_with_routing full chain — composition of the sA2 merge with the
        // fresh-node INSERT + conditional review_queue 'classify' enqueue. Has a DB write side
        // effect, so it follows the node-save shape: DSN-missing OR kill switch ⇒ harness
        // fallback (zkc_ingest.py drives the production oracle); otherwise the Rust A-path runs.
        "unit-ingest-domain" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            if sent_to_original("INGEST_DOMAIN") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_ingest.py", &name, &args));
            }
            ingest_domain::run(&name, &args, dsn.as_deref())
        }
        // sB1b (ADR-0022 §五 Open-1(b)): Rust provider transport for Ollama /api/embed.
        // No DB, so not DSN-gated; base_url is an injected param (fake-Ollama in recording,
        // real Ollama in production). Kill switch → zkc_embed_transport.py (calls the
        // encoder.encode_texts oracle) for the double-evidence parity.
        "unit-encoder-transport" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            if sent_to_original("ENCODER_TRANSPORT") {
                return Some(harness_fallback("scripts/zkc_embed_transport.py", "embed", &args));
            }
            Some(encoder_transport::run(&name, &args))
        }
        // sB2 (ADR-0022 §四): zkc_capture success path front door（撤 not-ported）。
        // DB write surface → ingest-domain shape: DSN missing OR kill switch ⇒ harness
        // fallback (scripts/zkc_capture.py drives the production capture_documents oracle).
        "unit-capture" => {
            let (name, _raw, args) = match unit_args(matches) {
                Ok(parsed) => parsed,
                Err(code) => return Some(code),
            };
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            if sent_to_original("CAPTURE") || dsn.is_none() {
                return Some(harness_fallback("scripts/zkc_capture.py", &name, &args));
            }
            capture_domain::run(&name, &args, dsn.as_deref())
        }
        crate::cli::ROOT => {
            if sent_to_original("METRICS_SNAPSHOT") {
                return None;
            }
            let storage = matches.get_one::<String>("storage")?.as_str();
            let dsn = std::env::var("ZKC_PG_DSN").ok();
            metrics_report::dispatch(storage, dsn.as_deref())
        }
        _ => None,
    }
}
