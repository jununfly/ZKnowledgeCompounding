"""ZKC · 分流的对外契约入口（routing merge 的原始侧 / app-record 入口，sA2 / ADR-0021）。

`--mode merge` 驱动**未改动**的生产 `zkc.routing.route_text`，把双信号合成分流的非确定性来源
全部出参化（ADR-0021 §二「provider 出参化」），Python 侧即 Rust `unit-routing-domain` 的 oracle：

    ZKC_ROUTING_TFIDF 无关：本入口不碰 spike-15 的 tfidf 原语，只跑生产 route_text。
    python3 scripts/zkc_routing.py --mode merge --decision '{"track":"static","confidence":0.9}' \
        --llm-available true --client-healthy true --llm-gate 0.5 \
        --lexical-present true --lex-track static --lex-conf 0.7 --lex-gate 0.4 --require-dual true

刻意约束（与 zkc_search.py 同口径，避免编码/浮点雷区）：
  - 无 store / 无 DSN：route_text 是纯函数，唯一非确定性是注入的 LLM client 与词法 router，
    二者在本 harness 内用 canned 替身固化（CannedClient / CannedLexical），生产 domain 零改动。
  - 出参 = canned「provider 输出」本身（ADR-0021 缝）：信号 A 的 decision dict、信号 B 的
    词法预测（lex_track/lex_conf/lex_gate）都按结果给定，Ollama HTTP / 采样 / tfidf 拟合不参与录制。
  - RoutingResult 字段序即契约序（asdict 插入序）：track, confidence, llm_track, llm_conf,
    lexical_track, lexical_conf, source, aborted。ensure_ascii=False 保留中文，indent=2 对齐
    Rust `serde_json::to_string_pretty`（serde_json preserve_order 保键序；ryu≈float repr）。
"""
from __future__ import annotations

import argparse
import dataclasses
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc import routing as RT
from zkc import tuning


class CannedClient(RT.ChatClient):
    """固化信号 A：chat_json 恒返回给定 decision dict；health() 按 client_healthy。

    生产 DecisionRouter.predict 会调 self.client.chat_json / route_text 在线前调 health()。
    decision=None → chat_json 返回 None → predict 解析为 (None, 0.0)（与解析失败同路）。
    """

    def __init__(self, decision, healthy: bool):
        self._decision = decision
        self._healthy = healthy

    def chat_json(self, system, user):
        return self._decision

    def health(self) -> bool:
        return self._healthy


class CannedLexical:
    """固化信号 B（词法预测已收口于 unit-routing，此按其结果给定）：predict 返回 canned
    (track, conf)，并暴露 .gate 供 route_text 的门槛复核。生产 route_text 只用这两个面。"""

    def __init__(self, track, conf, gate):
        self._track = track
        self._conf = conf
        self.gate = gate

    def predict(self, text):
        return self._track, self._conf


def _to_bool(value) -> bool:
    """容错布尔解析。app-record 走 JSON 原生 true/false；kill-switch 回退经 harness_fallback 把
    JSON bool 渲染为 Python 风格的 'True'/'False' 再当 flag 值传入，也接受字符串 'true'/'false'/'1'/'0'。
    两侧（直跑 harness 与回退）解析结果必须一致，否则 Rust parity 失去 oracle 意义。"""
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


def run_merge(*, decision, llm_available, client_healthy, llm_gate,
              lexical_present, lex_track, lex_conf, lex_gate, require_dual) -> dict:
    llm_available = _to_bool(llm_available)
    client_healthy = _to_bool(client_healthy)
    lexical_present = _to_bool(lexical_present)
    require_dual = _to_bool(require_dual)
    dr = RT.DecisionRouter(CannedClient(decision, client_healthy), gate=llm_gate)
    lr = CannedLexical(lex_track, lex_conf, lex_gate) if lexical_present else None
    res = RT.route_text(
        "",  # text 不参与判定（decision/词法结果已固化），留空即可
        dr, lr, llm_available=llm_available, require_dual_signal=require_dual,
    )
    return dataclasses.asdict(res)


def main() -> None:
    ap = argparse.ArgumentParser(description="ZKC 双信号分流（JSON 契约）")
    ap.add_argument("--mode", default="merge", choices=["merge"])
    ap.add_argument("--decision", default=None,
                    help="信号 A 的 canned decision dict（JSON 对象，或 null/非法→(None,0.0)）")
    # 布尔类 flag：接受 JSON 原生 true/false、harness_fallback 渲染的 True/False、字符串 true/false/1/0。
    # 缺省语义 = 生产 route_text 默认（llm_available=True / lexical_present=True / client_healthy=True）。
    ap.add_argument("--llm-available", dest="llm_available", default=True)
    ap.add_argument("--client-healthy", dest="client_healthy", default=True)
    ap.add_argument("--llm-gate", dest="llm_gate", type=float,
                    default=tuning.get("ROUTING_LLM_CONF_GATE"))
    ap.add_argument("--lexical-present", dest="lexical_present", default=True)
    ap.add_argument("--lex-track", dest="lex_track", default=None,
                    help="信号 B canned 轨道（static/dynamic；缺省/null→None=无法判定）")
    ap.add_argument("--lex-conf", dest="lex_conf", type=float, default=0.0)
    ap.add_argument("--lex-gate", dest="lex_gate", type=float,
                    default=tuning.get("ROUTING_LEXICAL_CONF_GATE"))
    ap.add_argument("--require-dual", dest="require_dual", default=None,
                    help="缺省 None→生产默认 tuning.get('ROUTING_REQUIRE_DUAL_SIGNAL')")
    args = ap.parse_args()

    decision = None
    if args.decision is not None and args.decision != "null":
        decision = json.loads(args.decision)  # 可为 dict，或 list/str 等（生产 predict 视作非 dict→None）

    # require_dual=None 时把生产默认固化成显式值，供 Rust 对照（两侧同源、无隐式 tuning 差异）。
    require_dual = args.require_dual
    if require_dual is None:
        require_dual = tuning.get("ROUTING_REQUIRE_DUAL_SIGNAL")

    out = run_merge(
        decision=decision, llm_available=args.llm_available, client_healthy=args.client_healthy,
        llm_gate=args.llm_gate, lexical_present=args.lexical_present,
        lex_track=args.lex_track, lex_conf=args.lex_conf, lex_gate=args.lex_gate,
        require_dual=require_dual,
    )
    print(json.dumps(out, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
