//! The Rust port of `spikes/spike-28-cli-parser/pure_bridge.py`, with the grammar owned by `clap`.
//!
//! `parse_argv(argv)` = the **valid-argv → namespace-dict** mapping of `zkc.cli.parse_args`.
//! clap supplies subcommand dispatch, defaults, `store_true` flags, `choices` and dest renaming —
//! i.e. the parsing `cli.py` gets from argparse — so this port declares the command tree once and
//! projects it into the namespace dict (the projection is folded into one `emit` helper).
//!
//! BOUNDED to valid argv (finding 26): argparse's `SystemExit`/usage and unique-prefix matching are
//! library seams, out of scope; only canonical valid argv is recorded, so a parse `Err` never enters
//! a recorded diff. Output **key order mirrors `vars(Namespace)`** so recorded dicts byte-match.

#![forbid(unsafe_code)]

use clap::{ArgAction, Parser, Subcommand};
use serde_json::{Map, Value, json};

#[derive(Parser)]
#[command(name = "zkc", disable_help_flag = true, disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Daily(Storage),
    Meter(StorageJson),
    P64(StorageJson),
    Decide(Decide),
    Archive(Archive),
    Tombstone(Tombstone),
    Embed(Embed),
}

// shared clap shapes
#[derive(Parser)]
struct Storage {
    #[arg(long, default_value = "pg")]
    storage: String,
}
#[derive(Parser)]
struct StorageJson {
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

#[derive(Parser)]
struct Decide {
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long)]
    id: Option<String>,
    #[arg(long, value_parser = ["still_valid", "changed", "stale", "browse"])]
    verdict: Option<String>,
    #[arg(long)]
    content: Option<String>,
    #[arg(long, value_parser = ["cover", "purge"])]
    stale_branch: Option<String>,
    #[arg(long, action = ArgAction::SetTrue)]
    list: bool,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

#[derive(Parser)]
struct Archive {
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long, action = ArgAction::SetTrue)]
    corpus: bool,
    #[arg(long, action = ArgAction::SetTrue)]
    dry_run: bool,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

#[derive(Parser)]
struct Embed {
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long, action = ArgAction::SetTrue)]
    dry_run: bool,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

#[derive(Parser)]
struct Tombstone {
    #[command(subcommand)]
    action: TombAction,
}

#[derive(Subcommand)]
enum TombAction {
    Mark(NodeOp),
    Restore(NodeOp),
    Sweep(Sweep),
}

#[derive(Parser)]
struct NodeOp {
    #[arg(long, required = true)]
    id: String,
    #[arg(long)]
    operator: Option<String>,
    #[arg(long)]
    reason: Option<String>,
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

#[derive(Parser)]
struct Sweep {
    #[arg(long, default_value = "daily-automation")]
    // recorded-literal: cli.py sweep --operator default
    operator: String,
    #[arg(long, action = ArgAction::SetTrue)]
    dry_run: bool,
    #[arg(long, default_value = "pg")]
    storage: String,
    #[arg(long, action = ArgAction::SetTrue)]
    json: bool,
}

fn opt(v: Option<String>) -> Value {
    v.map(Value::from).unwrap_or(Value::Null)
}

/// Namespace dict: `command` first, optional `tombstone_action`, then per-subcommand keys in
/// `vars(Namespace)` order.
fn emit(cmd: &str, action: Option<&str>, fields: &[(&str, Value)]) -> Value {
    let mut m = Map::new();
    m.insert("command".to_string(), json!(cmd));
    if let Some(a) = action {
        m.insert("tombstone_action".to_string(), json!(a));
    }
    for (k, v) in fields {
        m.insert((*k).to_string(), v.clone());
    }
    Value::Object(m)
}

fn node_keys(
    id: String,
    operator: Option<String>,
    reason: Option<String>,
    storage: String,
    json: bool,
) -> Vec<(&'static str, Value)> {
    vec![
        ("id", json!(id)),
        ("operator", opt(operator)),
        ("reason", opt(reason)),
        ("storage", json!(storage)),
        ("json", json!(json)),
    ]
}

/// Port of `parse_argv` (`spikes/spike-28-cli-parser/pure_bridge.py:26`).
pub fn parse_argv(argv: Value) -> Result<Value, String> {
    let toks = argv.as_array().ok_or("TypeError: argv is not a list")?;
    let mut args: Vec<String> = Vec::with_capacity(toks.len() + 1);
    args.push("zkc".to_string()); // clap argv[0] = program name; recorded argv has none
    for t in toks {
        args.push(
            t.as_str()
                .ok_or("TypeError: argv token is not a string")?
                .to_string(),
        );
    }
    let cli = Cli::try_parse_from(args).map_err(|e| format!("error: {e}"))?;
    let out = match cli.command {
        Cmd::Daily(a) => emit("daily", None, &[("storage", json!(a.storage))]),
        Cmd::Meter(a) => emit(
            "meter",
            None,
            &[("storage", json!(a.storage)), ("json", json!(a.json))],
        ),
        Cmd::P64(a) => emit(
            "p64",
            None,
            &[("storage", json!(a.storage)), ("json", json!(a.json))],
        ),
        Cmd::Decide(a) => emit(
            "decide",
            None,
            &[
                ("storage", json!(a.storage)),
                ("id", opt(a.id)),
                ("verdict", opt(a.verdict)),
                ("content", opt(a.content)),
                ("stale_branch", opt(a.stale_branch)),
                ("list", json!(a.list)),
                ("json", json!(a.json)),
            ],
        ),
        Cmd::Archive(a) => emit(
            "archive",
            None,
            &[
                ("storage", json!(a.storage)),
                ("corpus", json!(a.corpus)),
                ("dry_run", json!(a.dry_run)),
                ("json", json!(a.json)),
            ],
        ),
        Cmd::Embed(a) => emit(
            "embed",
            None,
            &[
                ("storage", json!(a.storage)),
                ("dry_run", json!(a.dry_run)),
                ("json", json!(a.json)),
            ],
        ),
        Cmd::Tombstone(t) => match t.action {
            TombAction::Mark(a) => emit(
                "tombstone",
                Some("mark"),
                &node_keys(a.id, a.operator, a.reason, a.storage, a.json),
            ),
            TombAction::Restore(a) => emit(
                "tombstone",
                Some("restore"),
                &node_keys(a.id, a.operator, a.reason, a.storage, a.json),
            ),
            TombAction::Sweep(a) => emit(
                "tombstone",
                Some("sweep"),
                &[
                    ("operator", json!(a.operator)),
                    ("dry_run", json!(a.dry_run)),
                    ("storage", json!(a.storage)),
                    ("json", json!(a.json)),
                ],
            ),
        },
    };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn argv(v: &[&str]) -> Value {
        Value::Array(v.iter().map(|s| json!(s)).collect())
    }

    #[test]
    fn daily_and_meter() {
        assert_eq!(
            parse_argv(argv(&["daily"])).unwrap(),
            json!({"command": "daily", "storage": "pg"})
        );
        assert_eq!(
            parse_argv(argv(&["meter", "--json"])).unwrap(),
            json!({"command": "meter", "storage": "pg", "json": true})
        );
    }

    #[test]
    fn decide_order_and_nulls() {
        let d = parse_argv(argv(&[
            "decide",
            "--id",
            "X",
            "--verdict",
            "stale",
            "--stale-branch",
            "cover",
            "--content",
            "c",
            "--json",
            "--list",
        ]))
        .unwrap();
        let keys: Vec<&str> = d.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "command",
                "storage",
                "id",
                "verdict",
                "content",
                "stale_branch",
                "list",
                "json"
            ]
        );
        assert_eq!(d["stale_branch"], json!("cover"));
        let empty = parse_argv(argv(&["decide"])).unwrap();
        assert_eq!(empty["id"], Value::Null);
        assert_eq!(empty["list"], json!(false));
    }

    #[test]
    fn nested_tombstone() {
        let s = parse_argv(argv(&["tombstone", "sweep", "--dry-run"])).unwrap();
        assert_eq!(s["operator"], json!("daily-automation"));
        assert_eq!(s["dry_run"], json!(true));
        let m = parse_argv(argv(&[
            "tombstone",
            "mark",
            "--id",
            "X",
            "--operator",
            "zj",
            "--reason",
            "r",
        ]))
        .unwrap();
        assert_eq!(m["tombstone_action"], json!("mark"));
        let r = parse_argv(argv(&[
            "tombstone",
            "restore",
            "--id",
            "Y",
            "--operator",
            "zj",
        ]))
        .unwrap();
        assert_eq!(r["reason"], Value::Null);
    }
}
