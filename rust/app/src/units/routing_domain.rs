//! Pure (DB-free) A-path for the routing DUAL-SIGNAL MERGE (ADR-0021 slice sA2).
//! Mirrors `scripts/zkc_routing.py --mode merge`, which drives the production
//! `zkc.routing.route_text` with canned providers frozen per ADR-0021 §二「provider 出参化」:
//! signal A's LLM decision dict and signal B's lexical prediction (track/conf/gate) arrive as
//! unit PARAMETERS — the Ollama client, the tfidf fit, and the network never run here.
//!
//! Unlike `search_domain.rs` (sA1), `route_text` is a pure function: there is no DSN seam,
//! so the kill-switch fallback in `mod.rs` is the only path that leaves Rust, and there is no
//! `dsn.is_none()` gate. `run` always answers (never `None`) unless the fn name is unknown.
//!
//! Branch tree reproduced verbatim from routing.py (see dp-driven carrier context.md for the
//! line-by-line map): health auto-degrade (:317), offline lexical-only / abstain (:332-345),
//! online LLM-vague/low-confidence abstain (:348-354), dual-agree commit (:358-365),
//! abstain-disagree (:366-372), and llm-only single-signal commit (:374-380).
//! Output key order == `dataclasses.asdict(RoutingResult)` field order (serde_json preserve_order),
//! which the harness prints identically via `json.dumps(..., indent=2)`.

use serde_json::{Map, Value, json};

const VAGUE: &str = "unrouted"; // routing.py:40
// Production tuning defaults (PLACEHOLDER/SIMULATION values at record time), frozen so the
// absent-flag round-trip through `harness_fallback` matches the harness's own defaults.
pub(crate) const DEFAULT_LLM_GATE: f64 = 0.5; // tuning.ROUTING_LLM_CONF_GATE
const DEFAULT_LEX_GATE: f64 = 0.5; // tuning.ROUTING_LEXICAL_CONF_GATE
pub(crate) const DEFAULT_REQUIRE_DUAL: bool = true; // tuning.ROUTING_REQUIRE_DUAL_SIGNAL

/// Mirror of harness `_to_bool` / production truthiness for the flag-valued params.
/// JSON booleans pass through; numbers are non-zero; strings accept true/false/1/0/yes/no
/// case-insensitively (harness_fallback renders JSON bool `true` as Python-style `"True"`).
fn to_bool(v: &Value, default: bool) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0).unwrap_or(default),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        },
        _ => default, // Null / absent → production default
    }
}

fn f64_or(v: &Value, default: f64) -> f64 {
    v.as_f64().unwrap_or(default)
}

/// `DecisionRouter.predict` glue (routing.py:126-138): dict → (track|None, conf float|0.0);
/// non-dict / absent track ∉ {static,dynamic,vague} → None; non-numeric confidence → 0.0.
pub(crate) fn predict_llm(decision: &Value) -> (Option<String>, f64) {
    let obj = match decision.as_object() {
        Some(o) => o,
        None => return (None, 0.0),
    };
    let track = match obj.get("track").and_then(Value::as_str) {
        Some(t @ ("static" | "dynamic" | "vague")) => Some(t.to_string()),
        _ => None,
    };
    let conf = match obj.get("confidence") {
        Some(c) => c.as_f64().unwrap_or(0.0), // float(...) failure (str/None/bool) → 0.0
        None => 0.0,
    };
    (track, conf)
}

pub(crate) fn run_merge(p: &Value) -> Result<Value, String> {
    let get = |key: &str| p.get(key).cloned().unwrap_or(Value::Null);

    let mut llm_available = to_bool(&get("llm_available"), true);
    let client_healthy = to_bool(&get("client_healthy"), true);
    let require_dual = to_bool(&get("require_dual"), DEFAULT_REQUIRE_DUAL);
    let lexical_present = to_bool(&get("lexical_present"), true);
    let llm_gate = f64_or(&get("llm_gate"), DEFAULT_LLM_GATE);
    let lex_gate = f64_or(&get("lex_gate"), DEFAULT_LEX_GATE);

    // —— health auto-degrade (routing.py:317-318) ——
    if llm_available && !client_healthy {
        llm_available = false;
    }

    // —— signal A (LLM), online only (routing.py:320-324) ——
    let (mut llm_track, mut llm_conf) = (None, 0.0);
    if llm_available {
        let (t, c) = predict_llm(&get("decision"));
        llm_track = t;
        llm_conf = c;
    }

    // —— signal B (lexical), canned result (routing.py:326-329) ——
    let (lex_track, lex_conf) = if lexical_present {
        let lt = get("lex_track").as_str().map(str::to_string);
        let lc = get("lex_conf").as_f64().unwrap_or(0.0);
        (lt, lc)
    } else {
        (None, 0.0)
    };

    // —— offline fallback (routing.py:332-345) ——
    if !llm_available {
        if lexical_present {
            if let (Some(lt), true) = (&lex_track, lex_conf >= lex_gate) {
                return Ok(result(lt.clone(), lex_conf, None, 0.0, lex_track, lex_conf,
                    "lexical-only", Some("llm-unavailable-lexical-fallback")));
            }
        }
        return Ok(result(VAGUE.to_string(), 0.0, None, 0.0, lex_track, lex_conf,
            "abstain-offline", Some("llm-unavailable-and-lexical-undecided")));
    }

    // —— online: LLM vague / undecided / low-confidence → abstain-llm (routing.py:348-354) ——
    let llm_abstain = match llm_track.as_deref() {
        None | Some("vague") => true,
        _ => false,
    };
    if llm_abstain || llm_conf < llm_gate {
        return Ok(result(
            VAGUE.to_string(), llm_conf, llm_track.clone(), llm_conf,
            lex_track, lex_conf, "abstain-llm", Some("llm-low-confidence-or-vague"),
        ));
    }

    // —— online, LLM confident on a real track (routing.py:356-380) ——
    if require_dual && lexical_present {
        let agree = lex_track.is_some()
            && lex_conf >= lex_gate
            && lex_track.as_deref() == llm_track.as_deref();
        if agree {
            let conf = llm_conf.min(lex_conf); // min() returns the smaller, untouched
            return Ok(result(
                llm_track.clone().unwrap(), conf,
                llm_track, llm_conf, lex_track, lex_conf,
                "dual-agree", None,
            ));
        }
        return Ok(result(
            VAGUE.to_string(), llm_conf,
            llm_track, llm_conf, lex_track, lex_conf,
            "abstain-disagree", Some("signals-disagree-or-lexical-undecided"),
        ));
    }

    // —— no dual requirement / no lexical cross-check → single-signal commit (routing.py:374-380) ——
    Ok(result(
        llm_track.clone().unwrap(), llm_conf,
        llm_track, llm_conf, lex_track, lex_conf,
        "llm-only", Some("no-lexical-crosscheck"),
    ))
}

/// Assemble a RoutingResult in the exact `asdict` field order (the JSON contract order).
#[allow(clippy::too_many_arguments)]
fn result(
    track: String,
    confidence: f64,
    llm_track: Option<String>,
    llm_conf: f64,
    lexical_track: Option<String>,
    lexical_conf: f64,
    source: &str,
    aborted: Option<&str>,
) -> Value {
    let mut o = Map::new();
    o.insert("track".into(), json!(track));
    o.insert("confidence".into(), json!(confidence));
    o.insert("llm_track".into(), json!(llm_track));
    o.insert("llm_conf".into(), json!(llm_conf));
    o.insert("lexical_track".into(), json!(lexical_track));
    o.insert("lexical_conf".into(), json!(lexical_conf));
    o.insert("source".into(), json!(source));
    o.insert("aborted".into(), json!(aborted));
    Value::Object(o)
}

/// Front-door for `unit-routing-domain` (sA2). Pure: never returns `None` for a known fn
/// (no DB → no DSN fallback, unlike `search_domain::run`). `mod.rs` routes only the
/// `RUST_ANYTHING_UNIT_ROUTING_DOMAIN=original` kill switch to `zkc_routing.py`.
pub fn run(name: &str, args: &[Value], _dsn: Option<&str>) -> Option<std::process::ExitCode> {
    if name != "merge" {
        return Some(crate::units::fail(format!("unknown routing-domain fn: {name}")));
    }
    let params = args.first().cloned().unwrap_or(Value::Null);
    match run_merge(&params) {
        Ok(out) => {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(e) => Some(crate::units::fail(e)),
    }
}
