"""ZKC · `zkc_capture` success-path 的对外契约入口（A 路径原始侧 / app-record 入口，sB2 / ADR-0022 §四）。

`--mode capture` 驱动**未改动**的生产 `zkc.mcp.capture.capture_documents`：
provider 走**真实 transport**（`OllamaClient(url=--base-url)`，即 fake-Ollama；sB1b 同款钉法），
词法信号走真实 `LexicalRouter.fit(--corpus)`（sB2 D3 全量移植的 oracle 侧）。本 harness 是
Rust `unit-capture` / `mcp_stdio zkc_capture` A-path 的 oracle。

契约（stdout，投影后字段序 == capture.py 响应体 dict 插入序）：
  {"profile","profile_enabled","allowed_writes","forbidden_writes","gate","captured",
   "items":[{node_id,track,vague,routing_source,decay_score,untrusted,injection_markers,writes}],
   "decay_initialized","untrusted_items","injection_markers","note"}

D1 投影契约（zj 2026-12-02 拍板）：capture 成功响应体含 PG `gen_random_uuid()` 的 `node_id`——
随机值永不穿 stdout 契约，两侧统一把 `items[].node_id` 哑成 `"<uuid>"`（只记字段存在性 +
track/source/decay/count）；生产 MCP 响应体保持真实 uuid 不变。新 node 行带 `@@ingest@@`
title sentinel（dump.sh 谓词排除，sA3 先例）→ effects 基线不变。
D2：audit 事件（capture.py audit_sink）本 harness **不接**——Rust 前门同样不发，协议面无差异。

    python3 scripts/zkc_capture.py --mode capture \
        --documents '[{"title":"@@ingest@@a","content":"alpha beta"}]' \
        --base-url http://127.0.0.1:55440 --corpus rust/app-cases/lexical-corpus-sb2.json
"""
from __future__ import annotations

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc.mcp.capture import capture_documents
from zkc.repository import get_storage
from zkc.routing import DecisionRouter, LexicalRouter, OllamaClient, load_lexical_corpus


def project(response: dict) -> dict:
    """D1 投影：items[].node_id → "<uuid>"（两侧同形，随机值不穿契约）。"""
    out = json.loads(json.dumps(response))  # 深拷贝
    for item in out.get("items", []):
        if "node_id" in item:
            item["node_id"] = "<uuid>"
    return out


def run_capture(*, documents_json: str, base_url: str, corpus: str,
                llm_gate: float | None = None, require_dual: bool | None = None) -> dict:
    documents = json.loads(documents_json)
    client = OllamaClient(url=base_url)
    # gate/require_dual：显式旗标 > 生产 tuning（review 修复：两侧同源，不硬编码）。
    # require_dual 走 tuning.set 留痕覆写（route_text:317 缺省即 tuning.get）。
    if require_dual is not None:
        from datetime import date
        from zkc import tuning
        tuning.param("ROUTING_REQUIRE_DUAL_SIGNAL").set(
            require_dual, source=tuning.param("ROUTING_REQUIRE_DUAL_SIGNAL").source,
            when=date.today(), reason="zkc_capture oracle harness --require-dual",
        )
    dr = DecisionRouter(client, gate=llm_gate)
    examples = load_lexical_corpus(corpus) if corpus else []
    lr = LexicalRouter().fit(examples) if examples else None
    response = capture_documents(
        documents,
        store=get_storage("pg"),
        decision_router=dr,
        lexical_router=lr,
        llm_available=True,
        audit_sink=None,  # D2：不发 audit（Rust 前门同）
    )
    return project(response)


def main() -> None:
    ap = argparse.ArgumentParser(description="sB2 zkc_capture oracle harness")
    ap.add_argument("--mode", required=True, choices=["capture"])
    ap.add_argument("--documents", required=True, help="documents JSON 数组字面")
    ap.add_argument("--base-url", default=os.environ.get("ZKC_OLLAMA_URL", "http://localhost:11434"))
    ap.add_argument("--corpus", default=os.environ.get("ZKC_LEXICAL_CORPUS", "data/lexical_corpus.json"))
    ap.add_argument("--llm-gate", type=float, default=None,
                    help="缺省 → 生产 tuning.get('ROUTING_LLM_CONF_GATE')（DecisionRouter 缺省即此）")
    ap.add_argument("--require-dual", type=lambda v: v.lower() not in ("0", "false", "no"), default=None,
                    help="缺省 → 生产 tuning.get('ROUTING_REQUIRE_DUAL_SIGNAL')")
    # kill-switch 回退路径会透传 unit 全部 JSON 键（mod.rs harness_fallback kebab 1:1）；
    # valid_from 只影响 DB 写入列、不穿投影契约，oracle 侧接收后丢弃以保持 argv 兼容。
    ap.add_argument("--valid-from", default=None)
    args = ap.parse_args()
    print(json.dumps(run_capture(
        documents_json=args.documents, base_url=args.base_url, corpus=args.corpus,
        llm_gate=args.llm_gate, require_dual=args.require_dual,
    ), indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
