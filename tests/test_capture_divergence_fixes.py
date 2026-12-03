"""余留清单 #2/#4 分歧消除防漂移测试（ADR-0022 §七 → 全清）。

#2 空 title 校验：Python `capture_documents` 原为循环内惰性校验（前几条已入库
后撞空 title），Rust 前门为全量预校验（拒绝在先零写）。对齐后：多 doc 混入
空 title 时 Python 与 Rust 同为「零写入」拒绝。

#4 valid_from 时区：Python ingest 原用 naive 本地 `datetime.now()`，Rust 用
UTC（`now_rfc3339()`）。对齐后默认 valid_from 一律 aware UTC。
"""
from __future__ import annotations

import json
import unittest
from datetime import timezone

from zkc.ingest import ingest_with_routing
from zkc.mcp.wiring import build_zkc_server
from zkc.repository import get_storage
from zkc.routing import ChatClient, DecisionRouter


class FakeClient(ChatClient):
    def chat_json(self, system, user):
        return None

    def health(self):
        return False


class TestEmptyTitlePrevalidation(unittest.TestCase):
    """#2：多 doc 混入空 title → 拒绝在先、零写入（对齐 Rust 全量预校验）。"""

    def test_multi_doc_empty_title_rejects_without_partial_write(self):
        store = get_storage("memory")
        server = build_zkc_server(
            store_provider=lambda: store,
            routing_provider=lambda: (DecisionRouter(FakeClient()), None, False),
            audit_sink=lambda *a: None,
        )
        res = server.handle_message({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "zkc_capture", "arguments": {"documents": [
                {"title": "合法文档"},
                {"title": "   "},  # 空白 title：Rust 侧同样拒绝
            ]}},
        })
        self.assertTrue(res["result"]["isError"])
        self.assertEqual(store.nodes.list_by_track("unrouted"), [],
                         "空 title 拒绝必须零写入（前几条不得已入库）")


class TestValidFromUtc(unittest.TestCase):
    """#4：ingest 默认 valid_from 必须 aware UTC（对齐 Rust now_rfc3339）。"""

    def test_ingest_with_routing_default_valid_from_is_utc(self):
        store = get_storage("memory")
        node, _ = ingest_with_routing(
            title="时区对齐", content="x",
            decision_router=DecisionRouter(FakeClient()),
            llm_available=False, store=store,
        )
        self.assertIsNotNone(node.valid_from.tzinfo,
                             "valid_from 不得是 naive 本地时间（与 Rust UTC 分歧）")
        self.assertEqual(node.valid_from.utcoffset(), timezone.utc.utcoffset(None))

    def test_ingest_node_default_valid_from_is_utc(self):
        from zkc.ingest import ingest_node
        store = get_storage("memory")
        node = ingest_node(title="时区对齐", store=store)
        self.assertIsNotNone(node.valid_from.tzinfo)
        self.assertEqual(node.valid_from.utcoffset(), timezone.utc.utcoffset(None))


if __name__ == "__main__":
    unittest.main()
