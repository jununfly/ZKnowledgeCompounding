"""ZKC · ingest_with_routing 全链的对外契约入口（A 路径原始侧 / app-record 入口，sA3 / ADR-0021）。

`--mode ingest` 驱动**未改动**的生产 `zkc.ingest.ingest_with_routing`，把三处非确定性来源
全部出参化（ADR-0021 §二「provider 出参化」），Python 侧即 Rust `unit-ingest-domain` 的 oracle：

  - 信号 A（LLM decision dict）/ 信号 B（词法预测）：复用 sA2 的 CannedClient / CannedLexical，
    route_text 的 merge 已在先收口（unit-routing-domain），本入口不重算，只走 ingest 的组合。
  - 时钟：`valid_from` 固定字面（无 datetime.now 非确定性；先例 zkc_node_save.py --at）。
  - embedding：canned 向量直接作为形参（生产 ingest 不跑 encoder，embedding 本就是入参）。

契约（stdout，字段序即两侧写入序）：
  {"result":{RoutingResult 8 字段序},            # sA2 已证与生产 route_text 字节等价
   "node":{track,routing_confidence,decay_score,version_seq,title,content,
           embedding_present,valid_from_matches}, # 写后读新 node 的确定列，无 id / 无时间戳
   "queued":{open_count,action,reason}}           # 仅 VAGUE 入队 classify（写后读，无 id）

byte-parity 口径（承接既有实跑经验）：
  - 随机值（新 node/review_queue 的 gen_random_uuid id、created_at、tx_from）从不穿 stdout；
    node 新行由 dump.sh 的 `@@ingest@@` sentinel 谓词排除出 effects（title 非 dump 列 → 231 基线不变）。
  - routing_confidence / decay_score 走 `::float8`（real/float4 精度坑）→ 两侧同形 f64。
  - valid_from 不直穿时间戳：投影为 `valid_from = <字面>::timestamptz` 的 bool（先例 attn-reads has_purge）。
  - ingest_with_routing 内部 save()/enqueue() 各自 commit（pg.py:178/:886）→ 真提交，不回滚。

    python3 scripts/zkc_ingest.py --mode ingest --title '@@ingest@@static' \
        --decision '{"track":"static","confidence":0.9}' \
        --llm-available true --client-healthy true --llm-gate 0.5 \
        --lexical-present true --lex-track static --lex-conf 0.7 --lex-gate 0.4 \
        --valid-from 2026-05-01T00:00:00+00:00 --embedding '[1.0,2.0,3.0]'
"""
from __future__ import annotations

import argparse
import dataclasses
import datetime
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc import ingest as IN
from zkc import routing as RT
from zkc import tuning
from zkc.repository import get_storage


class CannedClient(RT.ChatClient):
    """固化信号 A：chat_json 恒返回给定 decision dict；health() 按 client_healthy（同 sA2）。"""

    def __init__(self, decision, healthy: bool):
        self._decision = decision
        self._healthy = healthy

    def chat_json(self, system, user):
        return self._decision

    def health(self) -> bool:
        return self._healthy


class CannedLexical:
    """固化信号 B（词法预测按结果给定，同 sA2）：predict 返回 canned (track, conf)，暴露 .gate。"""

    def __init__(self, track, conf, gate):
        self._track = track
        self._conf = conf
        self.gate = gate

    def predict(self, text):
        return self._track, self._conf


def _to_bool(value) -> bool:
    """容错布尔解析（同 zkc_routing.py）：JSON bool / 数字 / 'true'/'false'/'1'/'0'/'yes'/'no'。
    app-record 直跑 harness 走 JSON 原生值；kill-switch 回退经 harness_fallback 把 bool 渲染成
    Python 风格 'True'/'False' 传入，两侧解析结果必须一致，否则 Rust parity 失去 oracle 意义。"""
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return value != 0
    s = str(value).strip().lower()
    if s in ("true", "1", "yes"):
        return True
    if s in ("false", "0", "no"):
        return False
    raise ValueError(f"expected a boolean, got {value!r}")


def run_ingest(*, title, content, decision, llm_available, client_healthy, llm_gate,
               lexical_present, lex_track, lex_conf, lex_gate, valid_from, embedding) -> dict:
    """在 pg seed 库上驱动生产 ingest_with_routing，再以写后读确定列投影成契约。

    require_dual_signal **不作入参**：生产 ingest_with_routing 调 route_text 时省略该参，
    走 tuning.ROUTING_REQUIRE_DUAL_SIGNAL 默认（与 sA2 DEFAULT_REQUIRE_DUAL=true 同值），
    两侧一致。
    """
    store = get_storage("pg")
    dr = RT.DecisionRouter(CannedClient(decision, client_healthy), gate=llm_gate)
    lr = CannedLexical(lex_track, lex_conf, lex_gate) if lexical_present else None
    node, result = IN.ingest_with_routing(
        title=title, content=content,
        decision_router=dr, lexical_router=lr,
        llm_available=llm_available,
        valid_from=datetime.datetime.fromisoformat(valid_from),
        embedding=embedding,
        store=store,
    )

    cur = store._conn.cursor()
    # node 写后读（id 不穿契约；real→::float8 对齐；valid_from→ bool 存在性）
    cur.execute(
        "SELECT track, routing_confidence::float8, decay_score::float8, version_seq, "
        "       title, content, (embedding IS NOT NULL) AS emb_present, "
        "       (valid_from = %s::timestamptz) AS vf_match "
        "FROM public.node WHERE id = %s",
        (valid_from, str(node.id)),
    )
    r = cur.fetchone()
    node_view = {
        "track": r[0],
        "routing_confidence": r[1],
        "decay_score": r[2],
        "version_seq": r[3],
        "title": r[4],
        "content": r[5],
        "embedding_present": r[6],
        "valid_from_matches": r[7],
    }
    # review_queue 写后读（仅 VAGUE 会有一行；id/node_id 不穿契约，取 action/reason 定值）
    cur.execute(
        "SELECT count(*), min(action), min(reason) FROM public.review_queue "
        "WHERE node_id = %s AND resolved = false",
        (str(node.id),),
    )
    q = cur.fetchone()
    queued_view = {
        "open_count": q[0],
        "action": q[1],
        "reason": q[2],
    }
    out = {
        "result": dataclasses.asdict(result),
        "node": node_view,
        "queued": queued_view,
    }
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description="ZKC ingest_with_routing 全链（JSON 契约）")
    ap.add_argument("--mode", default="ingest", choices=["ingest"])
    ap.add_argument("--title", required=True)
    ap.add_argument("--content", default=None)
    ap.add_argument("--decision", default=None,
                    help="信号 A 的 canned decision dict（JSON，或 null/非法→(None,0.0)）")
    ap.add_argument("--llm-available", dest="llm_available", default=True)
    ap.add_argument("--client-healthy", dest="client_healthy", default=True)
    ap.add_argument("--llm-gate", dest="llm_gate", type=float,
                    default=tuning.get("ROUTING_LLM_CONF_GATE"))
    ap.add_argument("--lexical-present", dest="lexical_present", default=True)
    ap.add_argument("--lex-track", dest="lex_track", default=None)
    ap.add_argument("--lex-conf", dest="lex_conf", type=float, default=0.0)
    ap.add_argument("--lex-gate", dest="lex_gate", type=float,
                    default=tuning.get("ROUTING_LEXICAL_CONF_GATE"))
    ap.add_argument("--valid-from", dest="valid_from", default="2026-05-01T00:00:00+00:00")
    ap.add_argument("--embedding", default=None,
                    help="canned 向量（JSON 数组，或 null→列 NULL）")
    args = ap.parse_args()

    decision = None
    if args.decision is not None and args.decision != "null":
        decision = json.loads(args.decision)
    embedding = None
    if args.embedding is not None and args.embedding != "null":
        embedding = json.loads(args.embedding)

    out = run_ingest(
        title=args.title, content=args.content, decision=decision,
        llm_available=_to_bool(args.llm_available), client_healthy=_to_bool(args.client_healthy),
        llm_gate=args.llm_gate, lexical_present=_to_bool(args.lexical_present),
        lex_track=args.lex_track, lex_conf=args.lex_conf, lex_gate=args.lex_gate,
        valid_from=args.valid_from, embedding=embedding,
    )
    print(json.dumps(out, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
