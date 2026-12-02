"""sB3（ADR-0022 §五 Open-2 选项 ii）：web capture 前门翻 Rust 的守卫测试。

三分支（设计票 D3 拍板）：
① adapter 纯函数单测（run_capture web_face item → web 摘要投影）；
② rust_front_selected 选型矩阵（kill-switch / 注入缝 / DSN / 二进制存在性）；
③ Rust 前门 e2e（环境门控：ZKC_SB3_E2E=1 + ZKC_PG_DSN + fake-ollama，缺一 skip）。
byte-parity 仍钉在 Rust face（unit-capture 金标 + replay），web 层只钉选型与投影。
"""
import json
import os
import unittest

from zkc.web.app import (
    RUST_CAPTURE_BIN_DEFAULT,
    RUST_CAPTURE_BIN_ENV,
    RUST_CAPTURE_KILL_SWITCH,
    capture_summary_from_rust,
    rust_front_selected,
)

# run_capture(web_face=true) 单条 item 形状（capture_domain.rs sB3 扩展字段）
RUST_ITEM = {
    "node_id": "0f0e0d0c-0000-0000-0000-000000000001",
    "track": "static",
    "vague": False,
    "routing_source": "dual-agree",
    "decay_score": 0.0,
    "untrusted": False,
    "injection_markers": [],
    "writes": ["node"],
    "confidence": 0.9,
    "aborted": None,
    "llm_track": "static",
    "lexical_track": "static",
    "lexical_gate": 0.6123,
    "lexical_gate_source": "corpus-derived",
}


class AdapterTest(unittest.TestCase):
    def test_adapter_projects_to_web_summary_contract(self):
        s = capture_summary_from_rust(RUST_ITEM)
        self.assertEqual(list(s), [
            "node_id", "track", "confidence", "vague", "source", "aborted",
            "llm_track", "lexical_track", "lexical_gate", "lexical_gate_source",
        ])
        self.assertEqual(s["source"], "dual-agree")  # routing_source → source 重命名
        self.assertEqual(s["node_id"], RUST_ITEM["node_id"])  # 真实 uuid 透传（生产面不投影）
        self.assertFalse(s["vague"])

    def test_adapter_vague_item(self):
        item = dict(RUST_ITEM, track="unrouted", vague=True, confidence=0.0,
                    source="abstain-llm", aborted="llm-low-confidence-or-vague",
                    llm_track="vague", lexical_track=None)
        s = capture_summary_from_rust(item)
        self.assertTrue(s["vague"])
        self.assertEqual(s["aborted"], "llm-low-confidence-or-vague")
        self.assertIsNone(s["lexical_track"])


class FrontSelectionTest(unittest.TestCase):
    """选型矩阵：kill-switch > 注入缝 > DSN > 二进制存在性。"""

    def setUp(self):
        self._saved = {k: os.environ.get(k) for k in
                       (RUST_CAPTURE_KILL_SWITCH, RUST_CAPTURE_BIN_ENV, "ZKC_PG_DSN")}
        os.environ["ZKC_PG_DSN"] = "postgresql://fake"
        os.environ.pop(RUST_CAPTURE_KILL_SWITCH, None)
        os.environ[RUST_CAPTURE_BIN_ENV] = RUST_CAPTURE_BIN_DEFAULT

    def tearDown(self):
        for k, v in self._saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    def test_kill_switch_forces_python(self):
        os.environ[RUST_CAPTURE_KILL_SWITCH] = "off"
        self.assertFalse(rust_front_selected())
        os.environ[RUST_CAPTURE_KILL_SWITCH] = "original"
        self.assertFalse(rust_front_selected())
        os.environ[RUST_CAPTURE_KILL_SWITCH] = "0"
        self.assertFalse(rust_front_selected())

    def test_injection_seam_forces_python(self):
        # 测试注入 store / routers（Rust 侧不可见）→ 恒 Python
        self.assertFalse(rust_front_selected(store=object()))
        self.assertFalse(rust_front_selected(decision_router=object()))
        self.assertFalse(rust_front_selected(lexical_router=object()))

    def test_missing_dsn_or_bin_forces_python(self):
        os.environ.pop("ZKC_PG_DSN", None)
        self.assertFalse(rust_front_selected())
        os.environ["ZKC_PG_DSN"] = "postgresql://fake"
        os.environ[RUST_CAPTURE_BIN_ENV] = "/nonexistent/metrics-snapshot"
        self.assertFalse(rust_front_selected())


class RustFrontE2ETest(unittest.TestCase):
    """③ Rust 前门 e2e：须 ZKC_SB3_E2E=1 + ZKC_PG_DSN + fake-ollama（base_url env）。"""

    def test_capture_via_rust_front(self):
        if os.environ.get("ZKC_SB3_E2E") != "1" or not os.environ.get("ZKC_PG_DSN"):
            self.skipTest("e2e 门控：需 ZKC_SB3_E2E=1 + ZKC_PG_DSN + fake-ollama")
        try:
            from fastapi.testclient import TestClient
        except ImportError:
            self.skipTest("httpx/fastapi 不可用")
        from zkc.web.app import create_app

        app = create_app(lexical_corpus_path=None)
        with TestClient(app) as c:
            r = c.post("/capture", data={"note": "@@ingest@@e2e 离线兜底笔记"})
            self.assertEqual(r.status_code, 200)
            body = r.json()
            self.assertIn("track", body)
            self.assertIn("node_id", body)
            self.assertNotEqual(body["node_id"], "<uuid>")  # 生产面真实 uuid

    def _fetch_embedding_null(self, title):
        import psycopg
        dsn = os.environ["ZKC_PG_DSN"]
        with psycopg.connect(dsn) as conn:
            row = conn.execute(
                "select embedding is null from node where title = %s", (title,)
            ).fetchone()
        self.assertIsNotNone(row, "sentinel node 应存在")
        return row[0]

    def test_capture_encoder_supply_happy(self):
        """ticket:28：ZKC_CAPTURE_ENCODER=1 + fake embed → node 落 embedding。"""
        if os.environ.get("ZKC_SB3_E2E") != "1" or not os.environ.get("ZKC_PG_DSN"):
            self.skipTest("e2e 门控：需 ZKC_SB3_E2E=1 + ZKC_PG_DSN + fake-ollama")
        try:
            from fastapi.testclient import TestClient
        except ImportError:
            self.skipTest("httpx/fastapi 不可用")
        from zkc.web.app import create_app

        os.environ["ZKC_CAPTURE_ENCODER"] = "1"
        try:
            app = create_app(lexical_corpus_path=None)
            with TestClient(app) as c:
                r = c.post("/capture", data={"note": "@@ingest@@e2e encoder 供给"})
                self.assertEqual(r.status_code, 200)
            self.assertFalse(self._fetch_embedding_null("@@ingest@@e2e encoder 供给"),
                             "encoder opt-in → embedding 落列")
        finally:
            os.environ.pop("ZKC_CAPTURE_ENCODER", None)

    def test_capture_encoder_dead_port_degrades(self):
        """ticket:28：encoder 死端口 → 降级 NULL、capture 绝不抛（sA1 纪律）。"""
        if os.environ.get("ZKC_SB3_E2E") != "1" or not os.environ.get("ZKC_PG_DSN"):
            self.skipTest("e2e 门控：需 ZKC_SB3_E2E=1 + ZKC_PG_DSN + fake-ollama")
        try:
            from fastapi.testclient import TestClient
        except ImportError:
            self.skipTest("httpx/fastapi 不可用")
        from zkc.web.app import create_app

        os.environ["ZKC_CAPTURE_ENCODER"] = "1"
        os.environ["ZKC_ENCODER_URL"] = "http://127.0.0.1:55437"  # 故意空（sB2 conn-refused 先例）
        try:
            app = create_app(lexical_corpus_path=None)
            with TestClient(app) as c:
                r = c.post("/capture", data={"note": "@@ingest@@e2e encoder 降级"})
                self.assertEqual(r.status_code, 200)
            self.assertTrue(self._fetch_embedding_null("@@ingest@@e2e encoder 降级"),
                            "encoder 失败 → embedding NULL，capture 不阻塞")
        finally:
            os.environ.pop("ZKC_CAPTURE_ENCODER", None)
            os.environ.pop("ZKC_ENCODER_URL", None)


class SchemaExposureTest(unittest.TestCase):
    """ticket:27 评估落地：`encoder` 纳入 zkc_capture 对外契约 schema（opt-in、可选）。"""

    def _capture_schema(self):
        from zkc.transport.contract import TOOL_SCHEMAS
        return next(t["inputSchema"] for t in TOOL_SCHEMAS if t["name"] == "zkc_capture")

    def test_encoder_declared_optional(self):
        schema = self._capture_schema()
        self.assertIn("encoder", schema["properties"])
        self.assertEqual(schema["properties"]["encoder"]["type"], "object")
        self.assertEqual(schema["required"], ["documents"])  # 向后兼容：required 不变

    def test_encoder_type_validated(self):
        from zkc.transport.mcp_server import validate_arguments
        schema = self._capture_schema()
        good = {"documents": [{"title": "t"}], "encoder": {"base_url": "http://127.0.0.1:55440"}}
        self.assertIsNone(validate_arguments(schema, good))
        bad = {"documents": [{"title": "t"}], "encoder": ["not", "an", "object"]}
        self.assertIsNotNone(validate_arguments(schema, bad))


if __name__ == "__main__":
    unittest.main()
