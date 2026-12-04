"""ZKC · read-later 回看（R1/R2/R3）单测 + 真实 PG parity（PRD docs/prds/read-later-prd.md）。

memory 后端覆盖全部行为不变量（Web/CLI 可脱离 Ollama/PG 直测）；
末尾 `PgReadLaterTest`（skipUnless ZKC_RUN_PG_TESTS）钉住 pg/memory 等价与「不 bump
tx_from / 不写 node_history」的双时态纪律（护栏 F-PARITY / PRD §7.2）。
"""
from __future__ import annotations

import contextlib
import io
import os
import unittest
from datetime import datetime, timedelta, timezone
from uuid import uuid4

from fastapi import FastAPI
from fastapi.testclient import TestClient

from zkc import revisit as RV
from zkc import cli
from zkc.repository.memory import MemoryStorage
from zkc.repository.models import Node
from zkc.web.browse import register_browse_routes, search_payload

PAST = datetime(2026, 6, 1, tzinfo=timezone.utc)


def _static(title, *, created=PAST, state="unread", **kw):
    return Node(track="static", title=title, content=kw.pop("content", title + " 正文"),
                created_at=created, reading_state=state, **kw)


def _due_dynamic(title, *, now=PAST + timedelta(days=99)):
    # decay≥SURFACE(0.6) 且 last_reviewed+interval ≤ as_of → 进入 due
    return Node(track="dynamic", title=title, content=title, decay_score=0.9,
                review_interval=timedelta(days=1),
                last_reviewed_at=now - timedelta(days=5),
                created_at=now - timedelta(days=20))


# ---------------------------------------------------------------- R2 阅读状态位

class ReadingStateModelTest(unittest.TestCase):
    def test_fresh_node_default_unread(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("新存文章"))
        self.assertEqual(st.nodes.get(n.id).reading_state, "unread")

    def test_mark_read_bumps_version_not_tx_from_or_history(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("回看文"))
        before_hist = len(st.nodes.history(n.id))
        before_tx = st.nodes.get(n.id).tx_from
        before_ver = st.nodes.get(n.id).version_seq
        st.nodes.mark_read(n.id, "read", PAST + timedelta(days=1))
        after = st.nodes.get(n.id)
        self.assertEqual(after.reading_state, "read")
        # 轻量派生：version_seq 保活 OCC 自增，但 tx_from 不变、历史不增
        self.assertEqual(after.version_seq, before_ver + 1)
        self.assertEqual(after.tx_from, before_tx)
        self.assertEqual(len(st.nodes.history(n.id)), before_hist)

    def test_mark_read_idempotent_and_to_studied(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("细读"))
        st.nodes.mark_read(n.id, "read", PAST)
        st.nodes.mark_read(n.id, "studied", PAST + timedelta(days=2))
        self.assertEqual(st.nodes.get(n.id).reading_state, "studied")

    def test_invalid_reading_state_raises(self):
        st = MemoryStorage()
        with self.assertRaises(ValueError):
            st.nodes.save(Node(track="static", title="x", reading_state="wip"))

    def test_domain_mark_read_validation_and_tombstone(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("墓碑文"))
        with self.assertRaises(ValueError):
            RV.mark_read(st, str(n.id), "nope")
        st.nodes.tombstone(n.id, PAST)
        with self.assertRaises(RV.NodeNotFound):
            RV.mark_read(st, str(n.id), "read")
        # 墓碑节点未被改阅读态
        st.nodes._rows[n.id]  # 仍在库（墓碑=不可见非物理删）
        self.assertEqual(st.nodes.get(n.id).reading_state, "unread")


# ---------------------------------------------------------------- R1 单节点详情

class NodeDetailTest(unittest.TestCase):
    def test_full_content_and_history_summary(self):
        st = MemoryStorage()
        body = "这是一篇长文，" + "内容" * 80  # 远超 80 字 snippet
        n = st.nodes.save(_static("长文", content=body))
        st.nodes.save(n)  # 再 save 一次 → 版本链 2 条（历史 1 + 当前 1）
        v = RV.node_detail_view(st, str(n.id))
        self.assertEqual(v["content"], body)          # 全文，非截断
        self.assertEqual(v["track"], "static")
        self.assertIn("reading_state", v)
        self.assertGreaterEqual(v["history"]["version_count"], 2)
        self.assertIsNotNone(v["history"]["last_tx_from"])

    def test_tombstone_not_found(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("墓碑"))
        st.nodes.tombstone(n.id, PAST)
        with self.assertRaises(RV.NodeNotFound):
            RV.node_detail_view(st, str(n.id))

    def test_archived_direct_fetch_with_flag(self):
        # PRD §6 决策 2：archived 仍可直取并附 archived 标记
        st = MemoryStorage()
        n = st.nodes.save(_static("已归档文"))
        st.nodes.archive(n.id, PAST)
        v = RV.node_detail_view(st, str(n.id))
        self.assertTrue(v["archived"])
        self.assertIsNotNone(v["content"])


# ---------------------------------------------------------------- R3 回看候选（只读）

class RevisitCandidatesTest(unittest.TestCase):
    def _snapshot(self, st):
        return sorted(
            (str(n.id), n.reading_state, n.decay_score, n.version_seq, n.tx_from)
            for n in st.nodes._rows.values()
        )

    def test_unread_first_then_due_then_read(self):
        st = MemoryStorage()
        a = st.nodes.save(_static("旧未读", created=PAST))
        b = st.nodes.save(_static("新未读", created=PAST + timedelta(days=3)))
        c = st.nodes.save(_static("已读最新", created=PAST + timedelta(days=9), state="read"))
        d = st.nodes.save(_due_dynamic("到期动态"))
        r = RV.revisit_candidates(st, now=PAST + timedelta(days=99), cap=10)
        order = [it["id"] for it in r["items"]]
        self.assertEqual(order, [str(b.id), str(a.id), str(d.id), str(c.id)])
        self.assertEqual([it["reading_state"] for it in r["items"]][:2], ["unread", "unread"])

    def test_cap_and_readonly(self):
        st = MemoryStorage()
        for i in range(5):
            st.nodes.save(_static(f"文{i}", created=PAST + timedelta(days=i)))
        snap = self._snapshot(st)
        r = RV.revisit_candidates(st, cap=2)
        self.assertEqual(r["count"], 2)
        self.assertEqual(r["cap"], 2)
        # 只读：候选生成不改任何 node 状态
        self.assertEqual(self._snapshot(st), snap)

    def test_due_set_semantics_untouched(self):
        st = MemoryStorage()
        st.nodes.save(_due_dynamic("到期"))
        before = len(st.nodes.list_due_for_review(PAST + timedelta(days=99)))
        RV.revisit_candidates(st, now=PAST + timedelta(days=99), cap=20)
        after = len(st.nodes.list_due_for_review(PAST + timedelta(days=99)))
        self.assertEqual(before, after)  # 未刷新 decay、未动 due 集合


# ---------------------------------------------------------------- Web 层

class BrowseReadLaterHttpTest(unittest.TestCase):
    def setUp(self):
        self.store = MemoryStorage()
        self.n = self.store.nodes.save(_static("端点文", content="正文全文够长" * 40))
        self.arch = self.store.nodes.save(_static("归档文"))
        self.store.nodes.archive(self.arch.id, PAST)
        self.dead = self.store.nodes.save(_static("墓碑文"))
        self.store.nodes.tombstone(self.dead.id, PAST)
        app = FastAPI()
        register_browse_routes(app, self.store, encoder=None)
        self.client = TestClient(app)

    def test_detail_200_full_content(self):
        r = self.client.get(f"/browse/api/{self.n.id}")
        self.assertEqual(r.status_code, 200)
        self.assertIn("history", r.json())
        self.assertEqual(r.json()["reading_state"], "unread")

    def test_detail_tombstone_404_archived_200(self):
        self.assertEqual(self.client.get(f"/browse/api/{self.dead.id}").status_code, 404)
        ra = self.client.get(f"/browse/api/{self.arch.id}")
        self.assertEqual(ra.status_code, 200)
        self.assertTrue(ra.json()["archived"])

    def test_mark_read_endpoint(self):
        r = self.client.post(f"/browse/api/{self.n.id}/read", params={"state": "read"})
        self.assertEqual(r.status_code, 200)
        self.assertEqual(r.json()["reading_state"], "read")
        self.assertEqual(self.client.post(
            f"/browse/api/{self.n.id}/read", params={"state": "bogus"}).status_code, 400)
        self.assertEqual(self.client.post(
            f"/browse/api/{self.dead.id}/read", params={"state": "read"}).status_code, 404)

    def test_search_payload_exposes_reading_state(self):
        p = search_payload(self.store, q="端点文", encoder=None)
        self.assertEqual(p["hits"][0]["reading_state"], "unread")

    def test_review_later_mode(self):
        r = self.client.get("/browse/api", params={"mode": "review-later", "cap": 20})
        j = r.json()
        self.assertEqual(r.status_code, 200)
        self.assertIn("items", j) and self.assertIn("cap", j)


# ---------------------------------------------------------------- CLI 层

class CliReadLaterTest(unittest.TestCase):
    def _run(self, argv, store):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = cli.dispatch(cli.parse_args(argv), store=store)
        return rc, buf.getvalue()

    def test_read_marks_state(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("CLI文"))
        rc, out = self._run(["read", "--storage", "memory", "--id", str(n.id),
                             "--state", "studied", "--json"], st)
        self.assertEqual(rc, 0)
        self.assertEqual(st.nodes.get(n.id).reading_state, "studied")

    def test_read_bad_state_nonzero(self):
        st = MemoryStorage()
        n = st.nodes.save(_static("X"))
        with self.assertRaises(SystemExit):
            cli.parse_args(["read", "--id", str(n.id), "--state", "bogus"])  # choices 拦截

    def test_revisit_command(self):
        st = MemoryStorage()
        st.nodes.save(_static("候选1", created=PAST + timedelta(days=1)))
        rc, out = self._run(["revisit", "--storage", "memory", "--json", "--cap", "5"], st)
        self.assertEqual(rc, 0)
        self.assertIn("items", out)

    def test_daily_appends_revisit_block(self):
        st = MemoryStorage()
        st.nodes.save(_static("daily候选", content="x" * 200, created=PAST))
        rc, out = self._run(["daily", "--storage", "memory"], st)
        self.assertEqual(rc, 0)
        self.assertIn("回看候选", out)


# ---------------------------------------------------------------- 真实 PG parity

@unittest.skipUnless(
    os.environ.get("ZKC_RUN_PG_TESTS", "1") == "1",
    "Pg 集成测试需要 docker zkc-spike-pg + psycopg；设 ZKC_RUN_PG_TESTS=0 跳过",
)
class PgReadLaterTest(unittest.TestCase):
    TEST_DB = "zkc_read_later_test"

    @classmethod
    def setUpClass(cls):
        import psycopg
        from zkc import migrate
        cls._orig_dsn = os.environ.get("ZKC_PG_DSN")
        base_dsn = cls._orig_dsn or "postgresql://postgres:zkc@localhost:55433/zkc_dev"
        pg = psycopg.connect(base_dsn.replace("/zkc_dev", "/postgres"), autocommit=True)
        pg.execute(f'DROP DATABASE IF EXISTS "{cls.TEST_DB}" WITH (FORCE)')
        pg.execute(f'CREATE DATABASE "{cls.TEST_DB}"')
        pg.close()
        cls._test_dsn = base_dsn.replace("/zkc_dev", f"/{cls.TEST_DB}")
        migrate.apply_all(cls.TEST_DB)
        os.environ["ZKC_PG_DSN"] = cls._test_dsn

    @classmethod
    def tearDownClass(cls):
        import psycopg
        c = psycopg.connect(cls._test_dsn.replace(f"/{cls.TEST_DB}", "/postgres"), autocommit=True)
        c.execute(f'DROP DATABASE IF EXISTS "{cls.TEST_DB}" WITH (FORCE)')
        c.close()
        if cls._orig_dsn is None:
            os.environ.pop("ZKC_PG_DSN", None)
        else:
            os.environ["ZKC_PG_DSN"] = cls._orig_dsn

    def setUp(self):
        from zkc.repository import get_storage
        self.store = get_storage("pg")
        self.store.clear_all()

    def test_fresh_default_unread_and_mark_read_derived(self):
        n = self.store.nodes.save(Node(track="static", title="pg回看", content="正文"))
        self.assertEqual(self.store.nodes.get(n.id).reading_state, "unread")
        before_hist = len(self.store.nodes.history(n.id))
        before_tx = self.store.nodes.get(n.id).tx_from
        before_ver = self.store.nodes.get(n.id).version_seq
        self.store.nodes.mark_read(n.id, "read", datetime.now(timezone.utc))
        after = self.store.nodes.get(n.id)
        self.assertEqual(after.reading_state, "read")
        self.assertEqual(after.version_seq, before_ver + 1)
        self.assertEqual(after.tx_from, before_tx)          # 不 bump tx_from
        self.assertEqual(len(self.store.nodes.history(n.id)), before_hist)  # 不写历史

    def test_revisit_pg_matches_memory_shape(self):
        # pg 上 static 未读优先 + cap 形状与 memory 同构（等价测试，只读不写）
        st = self.store
        for i in range(3):
            st.nodes.save(Node(track="static", title=f"s{i}", content="c",
                               created_at=PAST + timedelta(days=i)))
        r = RV.revisit_candidates(st, cap=2)
        self.assertEqual(r["count"], 2)
        self.assertTrue(all(it["reading_state"] == "unread" for it in r["items"]))


if __name__ == "__main__":
    unittest.main()
