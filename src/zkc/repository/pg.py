"""ZKC · Postgres 实现（P1.2）：raw SQL + psycopg，不引入 SQLAlchemy ORM。

承接迁移决策（不回迁 Alembic）与 repository seam 约束（seam = raw SQL + repository）。
psycopg 懒加载于 connect()；本模块 import 不依赖 DB 驱动，便于无 DB 单测导入。
"""
from __future__ import annotations

from datetime import datetime, timedelta
from typing import Optional
from uuid import UUID

import psycopg
from psycopg.rows import dict_row
from psycopg.types.json import Json

from .. import tuning
from .connection import connect
from .errors import ConcurrentModification
from .models import (
    AttentionObservation,
    Claim,
    Context,
    Edge,
    LLMCallScore,
    MetricInputs,
    ModelingArtifact,
    Node,
    ReviewItem,
    SchedulableNode,
    TaskItem,
    TaskSpec,
)
from .protocols import (
    ArtifactRepository,
    AttentionRepository,
    ClaimRepository,
    ContextRepository,
    EdgeRepository,
    NodeRepository,
    ReviewQueueRepository,
    ScoreRepository,
    Storage,
    TaskQueueRepository,
)


def _vec_to_sql(emb) -> Optional[str]:
    if emb is None:
        return None
    return "[" + ",".join(repr(float(x)) for x in emb) + "]"


# embedding 列白名单（双列共存）：防列名注入，search/set 共用。
EMBEDDING_COLUMNS = {"embedding", "embedding_4096"}


def _sql_to_vec(val):
    if val is None:
        return None
    if isinstance(val, (list, tuple)):
        return [float(x) for x in val]
    s = str(val).strip()
    if s.startswith("["):
        s = s[1:]
    if s.endswith("]"):
        s = s[:-1]
    return [float(x) for x in s.split(",")] if s.strip() else []


class PgNodeRepository(NodeRepository):
    def __init__(self, conn, lock_hook=None) -> None:
        self._conn = conn
        # 测试/并发探针钩子：在「加行锁前」调用一次（默认 None 不触发）。
        # 并发测试通过它把两条写事务同步到同一屏障，确保 FOR UPDATE 之前双方都已
        # 就位，从而确定性地暴露无锁时的历史错乱。
        self._lock_hook = lock_hook

    # append-only 版本链：在「已持行锁」前提下把当前 node 行镜像进 node_history
    # （tx_to=clock_timestamp() 闭合）。两步同处一个事务：并发写者因 FOR UPDATE 阻塞
    # 到本事务提交，从而读到正确旧版再快照，杜绝「两事务同读旧态各自快照」导致历史错乱 /
    # 丢失更新（修复 2026-10-31 收尾时标注的并发竞态）。
    # 注：tx_from / tx_to 用 clock_timestamp()（真实执行时刻，随提交顺序单调递增），
    # 而非 now()（事务起始时刻）。否则「先开始但后提交」的事务会得到更早的 tx_from，
    # 使当前态在 history() 排序中落在历史版本之前，破坏「当前态恒为最后版本」不变量。
    def _locked_snapshot(self, cur, node_id: UUID) -> int:
        # 1) 锁住行并读出当前版本号（OCC 期望版本来源）；并发写者在此阻塞直到本事务提交
        cur.execute(
            "SELECT id, version_seq FROM public.node WHERE id=%(id)s FOR UPDATE",
            dict(id=node_id),
        )
        row = cur.fetchone()
        # 2) 快照当前行进历史表（tx_to=clock_timestamp() 闭合），连同 version_seq 一并镜像
        cur.execute(
            """
            INSERT INTO public.node_history
                (id, track, routing_confidence, title, content, valid_from, valid_to,
                 tx_from, decay_score, review_interval, last_reviewed_at,
                 attention_signal, created_at, embedding, archived_at, deleted_at,
                 baseline_interval, interval_source, tx_to, version_seq)
            SELECT id, track, routing_confidence, title, content, valid_from, valid_to,
                   tx_from, decay_score, review_interval, last_reviewed_at,
                   attention_signal, created_at, embedding, archived_at, deleted_at,
                   baseline_interval, interval_source, clock_timestamp(), version_seq
            FROM public.node WHERE id=%(id)s
            """,
            dict(id=node_id),
        )
        return int(row["version_seq"])

    def save(self, node: Node) -> Node:
        cur = self._conn.cursor(row_factory=dict_row)
        if node.id is None:
            cur.execute(
                """
                INSERT INTO public.node
                    (track, routing_confidence, title, content, valid_from, valid_to,
                     decay_score, review_interval, last_reviewed_at, attention_signal,
                     embedding, embedding_4096, archived_at, deleted_at,
                     baseline_interval, interval_source)
                VALUES (%(track)s, %(rc)s, %(title)s, %(content)s, %(vf)s, %(vt)s,
                        %(decay)s, %(ri)s, %(lr)s, %(att)s, %(emb)s::vector,
                        %(emb4096)s::vector, %(arch)s, %(deleted)s, %(bi)s, %(isrc)s)
                RETURNING id, created_at, tx_from, version_seq
                """,
                dict(
                    track=node.track, rc=node.routing_confidence, title=node.title,
                    content=node.content, vf=node.valid_from, vt=node.valid_to,
                    decay=node.decay_score, ri=node.review_interval, lr=node.last_reviewed_at,
                    att=node.attention_signal, emb=_vec_to_sql(node.embedding),
                    emb4096=_vec_to_sql(node.embedding_4096),
                    arch=node.archived_at, deleted=node.deleted_at,
                    bi=node.baseline_interval, isrc=node.interval_source,
                ),
            )
            r = cur.fetchone()
            node.id, node.created_at, node.tx_from, node.version_seq = (
                r["id"], r["created_at"], r["tx_from"], r["version_seq"])
        else:
            params = dict(
                id=node.id, track=node.track, rc=node.routing_confidence, title=node.title,
                content=node.content, vf=node.valid_from, vt=node.valid_to,
                decay=node.decay_score, ri=node.review_interval, lr=node.last_reviewed_at,
                att=node.attention_signal, emb=_vec_to_sql(node.embedding),
                emb4096=_vec_to_sql(node.embedding_4096),
                arch=node.archived_at, deleted=node.deleted_at,
                bi=node.baseline_interval, isrc=node.interval_source,
            )
            # append-only 版本链 + OCC：单事务内「FOR UPDATE 锁行 → 快照 → 更新当前行」。
            # 并发安全由悲观行锁 FOR UPDATE 保证（串行化，last-writer-wins 不变，不破坏单写者语义）。
            # version_seq 随每次写自增；WHERE 带 version_seq=锁后当前版本（expect 取自已持锁的
            # _locked_snapshot 返回值）——悲观锁下该值恒等于 DB 当前版本，故永不冲突。
            # 严格 OCC 能力（基于过期版本拒绝写）保留给：update_decay/set_interval 的显式
            # version_seq 参数、以及 claim/context 的 upsert（用调用方持有的版本做校验）。
            if self._lock_hook is not None:
                self._lock_hook()
            expect = self._locked_snapshot(cur, node.id)
            cur.execute(
                """
                UPDATE public.node SET
                    track=%(track)s, routing_confidence=%(rc)s, title=%(title)s,
                    content=%(content)s, valid_from=%(vf)s, valid_to=%(vt)s,
                    decay_score=%(decay)s, review_interval=%(ri)s,
                    last_reviewed_at=%(lr)s, attention_signal=%(att)s,
                    embedding=%(emb)s::vector, embedding_4096=%(emb4096)s::vector,
                    archived_at=%(arch)s, deleted_at=%(deleted)s,
                    baseline_interval=%(bi)s, interval_source=%(isrc)s,
                    version_seq = version_seq + 1,
                    tx_from=clock_timestamp()
                WHERE id=%(id)s AND version_seq=%(expect)s
                RETURNING id, created_at, tx_from, version_seq
                """,
                dict(params, expect=expect),
            )
            r = cur.fetchone()
            node.id, node.created_at, node.tx_from, node.version_seq = (
                r["id"], r["created_at"], r["tx_from"], r["version_seq"])
            node.tx_to = None
        self._conn.commit()
        return node

    def get(self, node_id: UUID) -> Node | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("SELECT * FROM public.node WHERE id=%(id)s", dict(id=node_id))
        row = cur.fetchone()
        return self._row_to_node(row) if row else None

    def history(self, node_id: UUID) -> list[Node]:
        # 显式列清单（双列共存起禁止 SELECT *）：node 已比 node_history 多出
        # embedding_4096（派生数据，按决策不入双时态历史），UNION 两侧必须同列。
        # 新增派生列时同样只加在 node、不改本清单。
        cols = ("id, track, routing_confidence, title, content, valid_from, valid_to, "
                "tx_from, decay_score, review_interval, last_reviewed_at, "
                "attention_signal, created_at, embedding, archived_at, deleted_at, "
                "baseline_interval, interval_source, tx_to, version_seq")
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            f"""
            SELECT {cols} FROM public.node_history WHERE id=%(id)s
            UNION ALL
            SELECT {cols} FROM public.node WHERE id=%(id)s
            ORDER BY tx_from
            """,
            dict(id=node_id),
        )
        return [self._row_to_node(r) for r in cur.fetchall()]

    def list_by_track(self, track: str) -> list[Node]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("SELECT * FROM public.node WHERE track=%(t)s", dict(t=track))
        return [self._row_to_node(r) for r in cur.fetchall()]

    # P5.1 结构化检索（R18：主检索路）。order 白名单防注入，参数化拼接。
    _SEARCH_ORDERS = {
        "created_desc": "ORDER BY created_at DESC NULLS LAST",
        "created_asc": "ORDER BY created_at ASC NULLS LAST",
        "decay_desc": "ORDER BY decay_score DESC NULLS LAST",
    }

    def search(
        self,
        track: str | None = None,
        q: str | None = None,
        decay_min: float | None = None,
        decay_max: float | None = None,
        include_archived: bool = False,
        order: str = "created_desc",
        limit: int = 50,
    ) -> list[Node]:
        if order not in self._SEARCH_ORDERS:
            raise ValueError(f"invalid order: {order}")
        where = []
        params: dict = dict(limit=max(1, int(limit)))
        # 墓碑全功能不可见（Q9）：不受 include_archived 控制。
        where.append("deleted_at IS NULL")
        if not include_archived:
            where.append("archived_at IS NULL")
        if track is not None:
            where.append("track = %(track)s")
            params["track"] = track
        if q:
            where.append("(title ILIKE %(q)s OR content ILIKE %(q)s)")
            params["q"] = f"%{q}%"
        if decay_min is not None:
            where.append("COALESCE(decay_score, 0) >= %(dmin)s")
            params["dmin"] = float(decay_min)
        if decay_max is not None:
            where.append("COALESCE(decay_score, 0) <= %(dmax)s")
            params["dmax"] = float(decay_max)
        sql = "SELECT * FROM public.node"
        if where:
            sql += " WHERE " + " AND ".join(where)
        sql += " " + self._SEARCH_ORDERS[order] + " LIMIT %(limit)s"
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(sql, params)
        return [self._row_to_node(r) for r in cur.fetchall()]

    def search_by_embedding(
        self,
        vector: list[float],
        k: int = 10,
        include_archived: bool = False,
        column: str = "embedding",
    ) -> list[tuple[Node, float]]:
        if column not in EMBEDDING_COLUMNS:
            raise ValueError(f"invalid embedding column: {column!r}")
        # 墓碑不可见不受 include_archived 控制；归档仅默认不可见。
        where = "AND archived_at IS NULL" if not include_archived else ""
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            f"""
            SELECT *, 1 - ({column} <=> %(v)s::vector) AS sim
            FROM public.node
            WHERE {column} IS NOT NULL AND deleted_at IS NULL {where}
            ORDER BY {column} <=> %(v)s::vector
            LIMIT %(k)s
            """,
            dict(v=_vec_to_sql(vector), k=max(1, int(k))),
        )
        return [(self._row_to_node(r), float(r["sim"])) for r in cur.fetchall()]

    def set_embedding_column(
        self, node_id: UUID, column: str, vector: list[float]
    ) -> None:
        """写入指定 embedding 列（轻量路径：不写 history、不 bump tx_from）。"""
        if column not in EMBEDDING_COLUMNS:
            raise ValueError(f"invalid embedding column: {column!r}")
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        cur.execute(
            "SELECT id, version_seq FROM public.node WHERE id=%(id)s FOR UPDATE",
            dict(id=node_id),
        )
        row = cur.fetchone()
        if row is None:
            raise KeyError(f"node not found: {node_id}")
        cur.execute(
            f"UPDATE public.node SET {column}=%(v)s::vector, "
            f"version_seq = version_seq + 1 WHERE id=%(id)s RETURNING version_seq",
            dict(v=_vec_to_sql(vector), id=node_id),
        )
        self._conn.commit()

    def list_due_for_review(self, as_of: datetime) -> list[Node]:
        # 阈值走 tuning（禁止裸数字，P1.4 铁律）：SURFACE_THRESHOLD=0.6 进入注意力
        surface = tuning.get("SURFACE_THRESHOLD")
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT * FROM public.node
            WHERE decay_score >= %(surface)s
              AND review_interval IS NOT NULL
              AND last_reviewed_at IS NOT NULL
              AND (last_reviewed_at + review_interval) <= %(as_of)s
              AND archived_at IS NULL
              AND deleted_at IS NULL
            """,
            dict(surface=surface, as_of=as_of),
        )
        return [self._row_to_node(r) for r in cur.fetchall()]

    def count_nodes_created_since(self, since: datetime) -> int:
        # 只读：今日/某时刻后创建的节点数（ingest 吞吐真值源，供每日收口 pushed）
        cur = self._conn.cursor()
        cur.execute(
            "SELECT count(*) FROM public.node WHERE created_at >= %(since)s",
            dict(since=since),
        )
        return int(cur.fetchone()[0])

    def update_decay(
        self, node_id: UUID, decay_score: float, version_seq: int | None = None
    ) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        # 轻量路径（c2 决议 A-1a，2026-10-31）：decay_score 是 compute_decay_score 的派生
        # 投影（由 last_reviewed_at+review_interval+now 可重算），并非事实 —— 不写 node_history、
        # 不 bump tx_from（tx_from 始终标记「上次事实变更」），仅更新派生列并自增 version_seq
        # 保活 OCC。FOR UPDATE 仍持行锁，保证并发写者串行（避免「两事务同读旧态各自更新」丢失更新）。
        cur.execute(
            "SELECT id, version_seq FROM public.node WHERE id=%(id)s FOR UPDATE",
            dict(id=node_id),
        )
        row = cur.fetchone()
        # version_seq 由调用方持有时做严格 OCC；为 None（兼容旧调用）仅自增，
        # 退化由 FOR UPDATE 悲观锁串行兜底。expect 优先用调用方版本，否则用锁后当前版。
        expect = version_seq if version_seq is not None else int(row["version_seq"])
        occ = "" if version_seq is None else " AND version_seq=%(expect)s"
        cur.execute(
            f"UPDATE public.node SET decay_score=%(d)s, version_seq = version_seq + 1 "
            f"WHERE id=%(id)s{occ} RETURNING version_seq",
            dict(d=decay_score, id=node_id, expect=expect),
        )
        r = cur.fetchone()
        if version_seq is not None and r is None:
            raise ConcurrentModification(
                f"node {node_id} decay 更新版本冲突：期望 version_seq={version_seq}"
            )
        self._conn.commit()

    def set_interval(
        self,
        node_id: UUID,
        interval: timedelta,
        source: str,
        reason: str,
        version_seq: int | None = None,
    ) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        current = self._locked_snapshot(cur, node_id)
        expect = version_seq if version_seq is not None else current
        occ = "" if version_seq is None else " AND version_seq=%(expect)s"
        cur.execute(
            f"""
            UPDATE public.node SET review_interval=%(iv)s, interval_source=%(src)s,
                   version_seq = version_seq + 1,
                   tx_from=clock_timestamp()
            WHERE id=%(id)s{occ} RETURNING version_seq
            """,
            dict(iv=interval, src=source, id=node_id, expect=expect),
        )
        r = cur.fetchone()
        if version_seq is not None and r is None:
            raise ConcurrentModification(
                f"node {node_id} interval 设置版本冲突：期望 version_seq={version_seq}"
            )
        self._conn.commit()

    def set_baseline_interval(
        self,
        node_id: UUID,
        interval: timedelta,
        source: str,
        reason: str,
    ) -> None:
        """L1 基线赋值：baseline_interval 与 review_interval 此刻一致（均来自 L1 估算）。"""
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        self._locked_snapshot(cur, node_id)
        cur.execute(
            """
            UPDATE public.node SET baseline_interval=%(iv)s, review_interval=%(iv)s,
                   interval_source=%(src)s, version_seq = version_seq + 1,
                   tx_from=clock_timestamp()
            WHERE id=%(id)s RETURNING version_seq
            """,
            dict(iv=interval, src=source, id=node_id),
        )
        self._conn.commit()

    def audit_interval(
        self,
        node_id: UUID,
        kind: str,
        old_days: float | None,
        new_days: float,
        reason: str,
        produced_by: UUID | None = None,
    ) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "INSERT INTO public.interval_adjustment "
            "(node_id, kind, old_days, new_days, reason, produced_by) VALUES (%s,%s,%s,%s,%s,%s)",
            (node_id, kind, old_days, new_days, reason, produced_by),
        )
        self._conn.commit()

    def mark_reviewed(self, node_id: UUID, at: datetime) -> None:
        """复审触碰：复位衰减时钟（last_reviewed_at=at, decay_score=0）。

        轻量路径（与 update_decay 一致）：decay_score 是派生投影，不写 node_history、
        不 bump tx_from；仅更新派生列并自增 version_seq 保活 OCC。
        """
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        cur.execute(
            "UPDATE public.node SET last_reviewed_at=%(at)s, decay_score=0,"
            " version_seq = version_seq + 1 WHERE id=%(id)s RETURNING version_seq",
            dict(at=at, id=node_id),
        )
        self._conn.commit()

    def archive(self, node_id: UUID, at: datetime) -> None:
        """单程票终局：置 archived_at（轻量路径，与 update_decay/mark_reviewed 一致）。"""
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        cur.execute(
            "UPDATE public.node SET archived_at=%(at)s, version_seq = version_seq + 1 "
            "WHERE id=%(id)s AND archived_at IS NULL RETURNING version_seq",
            dict(at=at, id=node_id),
        )
        self._conn.commit()

    def mark_read(self, node_id: UUID, state: str, at: datetime) -> None:
        """read-later R2：置阅读状态位（轻量路径，同 mark_reviewed/archive）。

        只改派生列 reading_state 并自增 version_seq 保活 OCC；不写 node_history、
        不 bump tx_from（阅读进度非双时态事实）。node 不存在则无行被更新（no-op）。
        """
        cur = self._conn.cursor(row_factory=dict_row)
        if self._lock_hook is not None:
            self._lock_hook()
        cur.execute(
            "UPDATE public.node SET reading_state=%(state)s, version_seq = version_seq + 1 "
            "WHERE id=%(id)s RETURNING version_seq",
            dict(state=state, id=node_id),
        )
        self._conn.commit()

    def tombstone(self, node_id: UUID, at: datetime) -> None:
        """墓碑软删：经 save 完整版本链路径写历史快照 + bump version_seq（非轻量路径）。
        幂等：对已墓碑节点保持原墓碑时刻。"""
        node = self.get(node_id)
        if node is None or node.deleted_at is not None:
            return
        node.deleted_at = at
        self.save(node)

    def restore(self, node_id: UUID) -> None:
        """墓碑恢复：清 deleted_at，经 save 写历史快照。幂等：未墓碑节点 no-op。"""
        node = self.get(node_id)
        if node is None or node.deleted_at is None:
            return
        node.deleted_at = None
        self.save(node)

    def list_tombstones_before(self, cutoff: datetime) -> list[Node]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.node "
            "WHERE deleted_at IS NOT NULL AND deleted_at <= %(cutoff)s",
            dict(cutoff=cutoff),
        )
        return [self._row_to_node(r) for r in cur.fetchall()]

    def hard_delete(self, node_id: UUID) -> None:
        """真删：删 node 行，关联表由 FK ON DELETE CASCADE 清。
        引用闸门/审计由上层 sweep 负责（S4/S5），本方法不检查、不写审计。"""
        cur = self._conn.cursor()
        if self._lock_hook is not None:
            self._lock_hook()
        cur.execute("DELETE FROM public.node WHERE id=%(id)s", dict(id=node_id))
        self._conn.commit()

    @staticmethod
    def _row_to_node(row) -> Node:
        d = dict(row)
        return Node(
            id=d["id"], track=d["track"], routing_confidence=d.get("routing_confidence"),
            title=d["title"], content=d.get("content"),
            valid_from=d.get("valid_from"), valid_to=d.get("valid_to"),
            tx_from=d.get("tx_from"), tx_to=d.get("tx_to"),
            decay_score=d["decay_score"], review_interval=d.get("review_interval"),
            last_reviewed_at=d.get("last_reviewed_at"),
            attention_signal=d.get("attention_signal", 0.0),
            embedding=_sql_to_vec(d.get("embedding")),
            embedding_4096=_sql_to_vec(d.get("embedding_4096")),
            archived_at=d.get("archived_at"),
            deleted_at=d.get("deleted_at"),
            reading_state=d.get("reading_state", "unread"),
            baseline_interval=d.get("baseline_interval"),
            interval_source=d.get("interval_source", "auto"),
            version_seq=d.get("version_seq", 1),
            created_at=d.get("created_at"),
        )


class PgClaimRepository(ClaimRepository):
    def __init__(self, conn) -> None:
        self._conn = conn

    def save(self, claim: Claim) -> Claim:
        cur = self._conn.cursor(row_factory=dict_row)
        if claim.id is None:
            cur.execute(
                """
                INSERT INTO public.meta_claim
                    (statement, level, confidence, evidence_refs, produced_by, revises,
                     faithfulness_status, faithfulness_route, judge_raw, judge_model,
                     human_verdict, human_verdict_at, version_seq)
                VALUES (%(st)s, %(lv)s, %(cf)s, %(ev)s::uuid[], %(pb)s, %(rv)s,
                        %(fs)s, %(fr)s, %(jr)s, %(jm)s, %(hv)s, %(hva)s, 1)
                RETURNING id, created_at, version_seq
                """,
                dict(
                    st=claim.statement, lv=claim.level, cf=claim.confidence,
                    ev=claim.evidence_refs, pb=claim.produced_by, rv=claim.revises,
                    fs=claim.faithfulness_status, fr=claim.faithfulness_route,
                    jr=Json(claim.judge_raw) if claim.judge_raw is not None else None, jm=claim.judge_model,
                    hv=claim.human_verdict, hva=claim.human_verdict_at,
                ),
            )
            r = cur.fetchone()
            claim.id, claim.created_at, claim.version_seq = (
                r["id"], r["created_at"], r["version_seq"])
        else:
            cur.execute(
                """
                INSERT INTO public.meta_claim
                    (id, statement, level, confidence, evidence_refs, produced_by, revises,
                     faithfulness_status, faithfulness_route, judge_raw, judge_model,
                     human_verdict, human_verdict_at, version_seq)
                VALUES (%(id)s, %(st)s, %(lv)s, %(cf)s, %(ev)s::uuid[], %(pb)s, %(rv)s,
                        %(fs)s, %(fr)s, %(jr)s, %(jm)s, %(hv)s, %(hva)s, 1)
                ON CONFLICT (id) DO UPDATE SET
                    statement=EXCLUDED.statement, level=EXCLUDED.level,
                    confidence=EXCLUDED.confidence, evidence_refs=EXCLUDED.evidence_refs,
                    produced_by=EXCLUDED.produced_by, revises=EXCLUDED.revises,
                    faithfulness_status=EXCLUDED.faithfulness_status,
                    faithfulness_route=EXCLUDED.faithfulness_route,
                    judge_raw=EXCLUDED.judge_raw, judge_model=EXCLUDED.judge_model,
                    human_verdict=EXCLUDED.human_verdict,
                    human_verdict_at=EXCLUDED.human_verdict_at,
                    version_seq = meta_claim.version_seq + 1
                WHERE meta_claim.version_seq = %(expect)s
                RETURNING id, created_at, version_seq
                """,
                dict(
                    id=claim.id, st=claim.statement, lv=claim.level, cf=claim.confidence,
                    ev=claim.evidence_refs, pb=claim.produced_by, rv=claim.revises,
                    fs=claim.faithfulness_status, fr=claim.faithfulness_route,
                    jr=Json(claim.judge_raw) if claim.judge_raw is not None else None, jm=claim.judge_model,
                    hv=claim.human_verdict, hva=claim.human_verdict_at,
                    expect=claim.version_seq,
                ),
            )
            r = cur.fetchone()
            if r is None:
                raise ConcurrentModification(
                    f"claim {claim.id} 版本冲突：期望 version_seq={claim.version_seq}，"
                    f"但当前态已被并发写推进（OCC 拒绝过期写入）"
                )
            claim.id, claim.created_at, claim.version_seq = (
                r["id"], r["created_at"], r["version_seq"])
        self._conn.commit()
        return claim

    def get(self, claim_id: UUID) -> Claim | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("SELECT * FROM public.meta_claim WHERE id=%(id)s", dict(id=claim_id))
        row = cur.fetchone()
        return self._row_to_claim(row) if row else None

    def list_by_evidence(self, node_id: UUID) -> list[Claim]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.meta_claim WHERE %(nid)s::uuid = ANY(evidence_refs)",
            dict(nid=node_id),
        )
        return [self._row_to_claim(r) for r in cur.fetchall()]

    def list_by_status(self, faithfulness_status: str) -> list[Claim]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.meta_claim WHERE faithfulness_status=%(fs)s ORDER BY created_at",
            dict(fs=faithfulness_status),
        )
        return [self._row_to_claim(r) for r in cur.fetchall()]

    def list_all(self, limit: int = 200) -> list[Claim]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.meta_claim ORDER BY created_at DESC NULLS LAST LIMIT %(limit)s",
            dict(limit=max(1, int(limit))),
        )
        return [self._row_to_claim(r) for r in cur.fetchall()]

    def delete(self, claim_id: UUID) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("DELETE FROM public.meta_claim WHERE id=%(id)s", dict(id=claim_id))
        self._conn.commit()

    @staticmethod
    def _row_to_claim(row) -> Claim:
        d = dict(row)
        return Claim(
            id=d["id"], statement=d["statement"], level=d.get("level"),
            confidence=d.get("confidence"), evidence_refs=list(d.get("evidence_refs") or []),
            produced_by=d.get("produced_by"), revises=d.get("revises"),
            faithfulness_status=d.get("faithfulness_status"),
            faithfulness_route=d.get("faithfulness_route"),
            judge_raw=d.get("judge_raw"), judge_model=d.get("judge_model"),
            human_verdict=d.get("human_verdict"), human_verdict_at=d.get("human_verdict_at"),
            version_seq=d.get("version_seq", 1),
            created_at=d.get("created_at"),
        )


class PgArtifactRepository(ArtifactRepository):
    """modeling_artifact（结合算子产物）。表在 0001 基线已存在；无 version_seq 列，不做 OCC。"""

    def __init__(self, conn) -> None:
        self._conn = conn

    def save(self, artifact: ModelingArtifact) -> ModelingArtifact:
        cur = self._conn.cursor(row_factory=dict_row)
        if artifact.id is None:
            cur.execute(
                """
                INSERT INTO public.modeling_artifact (title, kind, body, evidence_refs,
                                                      produced_by, revises)
                VALUES (%(ti)s, %(ki)s, %(bo)s, %(ev)s::uuid[], %(pb)s, %(rv)s)
                RETURNING id, tx_from
                """,
                dict(
                    ti=artifact.title, ki=artifact.kind,
                    bo=Json(artifact.body) if artifact.body is not None else Json({}),
                    ev=artifact.evidence_refs, pb=artifact.produced_by, rv=artifact.revises,
                ),
            )
        else:
            cur.execute(
                """
                INSERT INTO public.modeling_artifact (id, title, kind, body, evidence_refs,
                                                      produced_by, revises)
                VALUES (%(id)s, %(ti)s, %(ki)s, %(bo)s, %(ev)s::uuid[], %(pb)s, %(rv)s)
                ON CONFLICT (id) DO UPDATE SET
                    title=EXCLUDED.title, kind=EXCLUDED.kind, body=EXCLUDED.body,
                    evidence_refs=EXCLUDED.evidence_refs,
                    produced_by=EXCLUDED.produced_by, revises=EXCLUDED.revises
                RETURNING id, tx_from
                """,
                dict(
                    id=artifact.id, ti=artifact.title, ki=artifact.kind,
                    bo=Json(artifact.body) if artifact.body is not None else Json({}),
                    ev=artifact.evidence_refs, pb=artifact.produced_by, rv=artifact.revises,
                ),
            )
        r = cur.fetchone()
        artifact.id = r["id"]
        artifact.created_at = r["tx_from"]
        self._conn.commit()
        return artifact

    def get(self, artifact_id: UUID) -> ModelingArtifact | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.modeling_artifact WHERE id=%(id)s",
            dict(id=artifact_id),
        )
        row = cur.fetchone()
        return self._row_to_artifact(row) if row else None

    def list_by_evidence(self, node_id: UUID) -> list[ModelingArtifact]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.modeling_artifact WHERE %(nid)s::uuid = ANY(evidence_refs)",
            dict(nid=node_id),
        )
        return [self._row_to_artifact(r) for r in cur.fetchall()]

    def list_all(self, limit: int = 200) -> list[ModelingArtifact]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.modeling_artifact ORDER BY tx_from DESC NULLS LAST LIMIT %(limit)s",
            dict(limit=max(1, int(limit))),
        )
        return [self._row_to_artifact(r) for r in cur.fetchall()]

    def delete(self, artifact_id: UUID) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "DELETE FROM public.modeling_artifact WHERE id=%(id)s", dict(id=artifact_id))
        self._conn.commit()

    @staticmethod
    def _row_to_artifact(row) -> ModelingArtifact:
        d = dict(row)
        return ModelingArtifact(
            id=d["id"], title=d["title"], kind=d["kind"],
            body=d.get("body") or {}, evidence_refs=list(d.get("evidence_refs") or []),
            produced_by=d.get("produced_by"), revises=d.get("revises"),
            created_at=d.get("tx_from"),
        )


class PgEdgeRepository(EdgeRepository):
    def __init__(self, conn) -> None:
        self._conn = conn

    def link(self, src, dst, kind, weight=None, produced_by=None) -> Edge:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.edge (src, dst, kind, weight, produced_by)
            VALUES (%(src)s, %(dst)s, %(kind)s, %(w)s, %(pb)s)
            RETURNING id
            """,
            dict(src=src, dst=dst, kind=kind, w=weight, pb=produced_by),
        )
        eid = cur.fetchone()["id"]
        self._conn.commit()
        return Edge(id=eid, src=src, dst=dst, kind=kind, weight=weight, produced_by=produced_by)

    def list_for_node(self, node_id: UUID) -> list[Edge]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT id, src, dst, kind, weight, produced_by FROM public.edge "
            "WHERE src=%(nid)s OR dst=%(nid)s",
            dict(nid=node_id),
        )
        return [Edge(id=r["id"], src=r["src"], dst=r["dst"], kind=r["kind"], weight=r["weight"], produced_by=r["produced_by"])
                for r in cur.fetchall()]

    def delete(self, edge_id: UUID) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("DELETE FROM public.edge WHERE id=%(id)s", dict(id=edge_id))
        self._conn.commit()


class PgContextRepository(ContextRepository):
    def __init__(self, conn) -> None:
        self._conn = conn

    def save(self, context: Context) -> Context:
        cur = self._conn.cursor(row_factory=dict_row)
        if context.id is None:
            cur.execute(
                """
                INSERT INTO public.context (scope, label, title, produced_by, version_seq)
                VALUES (%(sc)s, %(lb)s, %(ti)s, %(pb)s, 1) RETURNING id, version_seq
                """,
                dict(sc=context.scope, lb=context.label, ti=context.title, pb=context.produced_by),
            )
            r = cur.fetchone()
            context.id, context.version_seq = r["id"], r["version_seq"]
        else:
            cur.execute(
                """
                INSERT INTO public.context (id, scope, label, title, produced_by, version_seq)
                VALUES (%(id)s, %(sc)s, %(lb)s, %(ti)s, %(pb)s, 1)
                ON CONFLICT (id) DO UPDATE SET
                    scope=EXCLUDED.scope, label=EXCLUDED.label,
                    title=EXCLUDED.title, produced_by=EXCLUDED.produced_by,
                    version_seq = context.version_seq + 1
                WHERE context.version_seq = %(expect)s
                RETURNING id, version_seq
                """,
                dict(id=context.id, sc=context.scope, lb=context.label,
                     ti=context.title, pb=context.produced_by, expect=context.version_seq),
            )
            r = cur.fetchone()
            if r is None:
                raise ConcurrentModification(
                    f"context {context.id} 版本冲突：期望 version_seq={context.version_seq}"
                )
            context.id, context.version_seq = r["id"], r["version_seq"]
        self._conn.commit()
        return context

    def add_member(self, context_id, node_id, weight=1.0, produced_by=None) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.context_member (context_id, node_id, weight, produced_by)
            VALUES (%(cid)s, %(nid)s, %(w)s, %(pb)s)
            ON CONFLICT (context_id, node_id) DO UPDATE SET weight=EXCLUDED.weight
            """,
            dict(cid=context_id, nid=node_id, w=weight, pb=produced_by),
        )
        self._conn.commit()

    def list_members(self, context_id: UUID) -> list[UUID]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT node_id FROM public.context_member WHERE context_id=%(cid)s",
            dict(cid=context_id),
        )
        return [r["node_id"] for r in cur.fetchall()]

    def list_for_node(self, node_id: UUID) -> list[Context]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT c.id, c.scope, c.label, c.title, c.produced_by, c.version_seq
            FROM public.context c
            JOIN public.context_member cm ON cm.context_id = c.id
            WHERE cm.node_id = %(nid)s
            """,
            dict(nid=node_id),
        )
        return [Context(id=r["id"], scope=r["scope"], label=r["label"], title=r["title"],
                        produced_by=r["produced_by"], version_seq=r.get("version_seq", 1))
                for r in cur.fetchall()]

    def add_member_human(self, context_id, node_id, weight=1.0) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.context_member (context_id, node_id, weight, produced_by)
            VALUES (%(cid)s, %(nid)s, %(w)s, NULL)
            ON CONFLICT (context_id, node_id) DO UPDATE SET weight=EXCLUDED.weight
            """,
            dict(cid=context_id, nid=node_id, w=weight),
        )
        self._conn.commit()

    def remove_member_human(self, context_id, node_id) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "DELETE FROM public.context_member "
            "WHERE context_id=%(cid)s AND node_id=%(nid)s AND produced_by IS NULL",
            dict(cid=context_id, nid=node_id),
        )
        self._conn.commit()

    def find_higher_dim_for_seed(self, node_id) -> UUID | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT c.id FROM public.context c
            JOIN public.context_member cm ON cm.context_id = c.id
            WHERE c.scope = 'higher_dim' AND cm.node_id = %(nid)s::uuid
            LIMIT 1
            """,
            dict(nid=str(node_id)),
        )
        r = cur.fetchone()
        return r["id"] if r else None


class PgReviewQueueRepository(ReviewQueueRepository):
    def __init__(self, conn) -> None:
        self._conn = conn

    def enqueue(self, node_id, action, reason=None) -> ReviewItem:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.review_queue (node_id, action, reason)
            VALUES (%(nid)s, %(act)s, %(rs)s) RETURNING id, created_at, resolved
            """,
            dict(nid=node_id, act=action, rs=reason),
        )
        r = cur.fetchone()
        iid, created_at, resolved = r["id"], r["created_at"], r["resolved"]
        self._conn.commit()
        return ReviewItem(id=iid, node_id=node_id, action=action, reason=reason,
                          created_at=created_at, resolved=resolved)

    def pop_open(self, limit=None) -> list[ReviewItem]:
        cur = self._conn.cursor(row_factory=dict_row)
        sql = ("SELECT id, node_id, action, reason, created_at, resolved "
               "FROM public.review_queue WHERE resolved=false ORDER BY created_at")
        if limit:
            sql += f" LIMIT {int(limit)}"
        cur.execute(sql)
        return [self._row_to_item(r) for r in cur.fetchall()]

    def resolve(self, item_id: UUID) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute("UPDATE public.review_queue SET resolved=true WHERE id=%(id)s", dict(id=item_id))
        self._conn.commit()

    def list_open(self) -> list[ReviewItem]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT id, node_id, action, reason, created_at, resolved "
            "FROM public.review_queue WHERE resolved=false ORDER BY created_at"
        )
        return [self._row_to_item(r) for r in cur.fetchall()]

    @staticmethod
    def _row_to_item(r) -> ReviewItem:
        return ReviewItem(id=r["id"], node_id=r["node_id"], action=r["action"], reason=r["reason"],
                          created_at=r["created_at"], resolved=r["resolved"])


class PgAttentionRepository(AttentionRepository):
    def __init__(self, conn) -> None:
        self._conn = conn

    def record_observation(self, obs: AttentionObservation) -> None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.attention_observation
                (day, pushed, completed, queue_remaining, labeled_completed)
            VALUES (%(day)s::date, %(p)s, %(c)s, %(q)s, %(l)s)
            ON CONFLICT (day) DO UPDATE SET
                pushed=EXCLUDED.pushed, completed=EXCLUDED.completed,
                queue_remaining=EXCLUDED.queue_remaining,
                labeled_completed=EXCLUDED.labeled_completed
            """,
            dict(day=obs.day.date() if isinstance(obs.day, datetime) else obs.day,
                 p=obs.pushed, c=obs.completed,
                 q=obs.queue_remaining, l=obs.labeled_completed),
        )
        self._conn.commit()

    def get(self, day) -> AttentionObservation | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT day, pushed, completed, queue_remaining, labeled_completed "
            "FROM public.attention_observation WHERE day=%(d)s::date",
            dict(d=day.date() if isinstance(day, datetime) else day),
        )
        r = cur.fetchone()
        if not r:
            return None
        return AttentionObservation(day=r["day"], pushed=r["pushed"], completed=r["completed"],
                                    queue_remaining=r["queue_remaining"],
                                    labeled_completed=r["labeled_completed"])

    def list_recent(self, days: int = 30) -> list[AttentionObservation]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT day, pushed, completed, queue_remaining, labeled_completed
            FROM public.attention_observation
            WHERE day >= current_date - %(days)s::int
            ORDER BY day DESC
            """,
            dict(days=days),
        )
        return [AttentionObservation(day=r["day"], pushed=r["pushed"], completed=r["completed"],
                                     queue_remaining=r["queue_remaining"],
                                     labeled_completed=r["labeled_completed"])
                for r in cur.fetchall()]

    def record_proposal(self, day, kind: str = "higher_dim", seed_id=None) -> None:
        cur = self._conn.cursor()
        d = day.date() if isinstance(day, datetime) else day
        sid = str(seed_id) if seed_id is not None else None
        cur.execute(
            "INSERT INTO public.proposal_log (day, kind, seed_id) VALUES (%s::date, %s, %s)",
            (d, kind, sid),
        )
        self._conn.commit()

    def count_proposals(self, day, kind: str = "higher_dim") -> int:
        cur = self._conn.cursor(row_factory=dict_row)
        d = day.date() if isinstance(day, datetime) else day
        cur.execute(
            "SELECT count(*) AS n FROM public.proposal_log WHERE day=%s::date AND kind=%s",
            (d, kind),
        )
        r = cur.fetchone()
        return int(r["n"]) if r else 0

    def dismissed_seed_ids(self, day) -> set:
        cur = self._conn.cursor(row_factory=dict_row)
        d = day.date() if isinstance(day, datetime) else day
        cur.execute(
            "SELECT seed_id FROM public.proposal_log "
            "WHERE day=%s::date AND kind='higher_dim_dismissed' AND seed_id IS NOT NULL",
            (d,),
        )
        from uuid import UUID

        # psycopg 已把 uuid 列转成 uuid.UUID 对象；内存 fake 返回 str。
        # 统一成 UUID：避免对 UUID 对象再包 UUID() 触发 'UUID' object has no attribute 'replace'。
        out: set = set()
        for r in cur.fetchall():
            sid = r["seed_id"]
            out.add(sid if isinstance(sid, UUID) else UUID(sid))
        return out


class PgScoreRepository(ScoreRepository):
    """llm_call_score（蒸馏结构化接线）：轻量 LLM 调用度量，append-only。"""

    def __init__(self, conn) -> None:
        self._conn = conn

    def record(self, score: LLMCallScore) -> LLMCallScore:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            INSERT INTO public.llm_call_score
              (operation, node_id, model, latency_ms, parse_ok, attempts,
               n_claims, n_citations, error, human_verdict)
            VALUES (%s, %s, %s, %s, %s, %s, %s, %s, %s, %s)
            RETURNING id, created_at
            """,
            (score.operation,
             str(score.node_id) if score.node_id is not None else None,
             score.model, score.latency_ms, score.parse_ok, score.attempts,
             score.n_claims, score.n_citations, score.error, score.human_verdict),
        )
        r = cur.fetchone()
        self._conn.commit()
        score.id = r["id"]
        score.created_at = r["created_at"]
        return score

    def set_human_verdict(self, score_id: UUID, verdict: str) -> None:
        if verdict not in ("good", "bad"):
            raise ValueError(f"invalid human_verdict: {verdict!r}")
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "UPDATE public.llm_call_score SET human_verdict=%s WHERE id=%s",
            (verdict, str(score_id)),
        )
        if cur.rowcount == 0:
            raise KeyError(f"llm_call_score not found: {score_id}")
        self._conn.commit()

    def list_recent(self, limit: int = 50) -> list[LLMCallScore]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT id, operation, node_id, model, latency_ms, parse_ok, attempts,
                   n_claims, n_citations, error, human_verdict, created_at
            FROM public.llm_call_score
            ORDER BY created_at DESC
            LIMIT %s
            """,
            (limit,),
        )
        out = []
        for r in cur.fetchall():
            out.append(LLMCallScore(
                id=r["id"], operation=r["operation"], node_id=r["node_id"],
                model=r["model"],
                latency_ms=float(r["latency_ms"]) if r["latency_ms"] is not None else None,
                parse_ok=bool(r["parse_ok"]), attempts=r["attempts"],
                n_claims=r["n_claims"], n_citations=r["n_citations"],
                error=r["error"], human_verdict=r["human_verdict"],
                created_at=r["created_at"],
            ))
        return out


class PgTaskQueueRepository(TaskQueueRepository):
    """task_queue（任务队列）：规则自动生成的 zj 待办队列，按 (day, kind) 幂等 upsert。"""

    def __init__(self, conn) -> None:
        self._conn = conn

    def ensure_today(self, specs: list[TaskSpec]) -> None:
        if not specs:
            return
        cur = self._conn.cursor()
        for s in specs:
            d = s.day.date() if isinstance(s.day, datetime) else s.day
            dd = s.due_date.date() if isinstance(s.due_date, datetime) else s.due_date
            # ON CONFLICT(day,kind) DO NOTHING：保留已存在项的 status（done 不被覆盖）
            cur.execute(
                """
                INSERT INTO public.task_queue
                    (day, category, kind, title, detail, due_date, source_rule, payload)
                VALUES (%s::date, %s, %s, %s, %s, %s::date, %s, %s)
                ON CONFLICT (day, kind) DO NOTHING
                """,
                (d, s.category, s.kind, s.title, s.detail, dd,
                 s.source_rule, Json(s.payload) if s.payload is not None else None),
            )
        self._conn.commit()

    def list_open(self, day) -> list[TaskItem]:
        return self._select(day, only_open=True)

    def list_by_day(self, day) -> list[TaskItem]:
        return self._select(day, only_open=False)

    def _select(self, day, only_open: bool) -> list[TaskItem]:
        cur = self._conn.cursor(row_factory=dict_row)
        sql = (
            "SELECT id, day, category, kind, title, detail, due_date, status, "
            "source_rule, payload, created_at, completed_at "
            "FROM public.task_queue WHERE day=%(d)s::date"
        )
        if only_open:
            sql += " AND status='open'"
        sql += " ORDER BY created_at"
        cur.execute(sql, dict(d=day.date() if isinstance(day, datetime) else day))
        return [self._row_to_item(r) for r in cur.fetchall()]

    def complete(self, task_id: UUID, at: datetime) -> TaskItem:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "UPDATE public.task_queue SET status='done', completed_at=%(at)s "
            "WHERE id=%(id)s RETURNING id, day, category, kind, title, detail, "
            "due_date, status, source_rule, payload, created_at, completed_at",
            dict(id=str(task_id), at=at),
        )
        r = cur.fetchone()
        if r is None:
            raise KeyError(f"task_queue not found: {task_id}")
        self._conn.commit()
        return self._row_to_item(r)

    def get(self, task_id: UUID) -> TaskItem | None:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT id, day, category, kind, title, detail, due_date, status, "
            "source_rule, payload, created_at, completed_at "
            "FROM public.task_queue WHERE id=%(id)s", dict(id=str(task_id))
        )
        r = cur.fetchone()
        return self._row_to_item(r) if r else None

    @staticmethod
    def _row_to_item(r) -> TaskItem:
        return TaskItem(
            id=r["id"], day=r["day"], category=r["category"], kind=r["kind"],
            title=r["title"], detail=r["detail"], due_date=r["due_date"],
            status=r["status"], source_rule=r["source_rule"], payload=r["payload"],
            created_at=r["created_at"], completed_at=r["completed_at"],
        )


class PgStorage(Storage):
    def __init__(self, conn=None) -> None:
        self._conn = conn or connect()
        self.nodes = PgNodeRepository(self._conn)
        self.claims = PgClaimRepository(self._conn)
        self.artifacts = PgArtifactRepository(self._conn)
        self.edges = PgEdgeRepository(self._conn)
        self.contexts = PgContextRepository(self._conn)
        self.review_queue = PgReviewQueueRepository(self._conn)
        self.attention = PgAttentionRepository(self._conn)
        self.scores = PgScoreRepository(self._conn)
        self.tasks = PgTaskQueueRepository(self._conn)

    def record_transform(self, kind: str, params: dict) -> UUID:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "INSERT INTO public.transform (kind, params) VALUES (%s, %s) RETURNING id",
            (kind, Json(params)),
        )
        tid = cur.fetchone()["id"]
        self._conn.commit()
        return tid

    def load_schedulable(self) -> list[SchedulableNode]:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT
              n.id,
              n.track,
              n.title,
              n.content,
              n.review_interval,
              n.baseline_interval,
              n.interval_source,
              COALESCE(n.decay_score, 0) AS decay_score,
              n.archived_at IS NOT NULL AS archived,
              ( EXISTS(SELECT 1 FROM public.meta_claim m
                         WHERE m.evidence_refs @> ARRAY[n.id] LIMIT 1)
                OR EXISTS(SELECT 1 FROM public.modeling_artifact a
                            WHERE a.evidence_refs @> ARRAY[n.id] LIMIT 1)
              ) AS captured,
              (SELECT count(*) FROM public.edge e WHERE e.src = n.id OR e.dst = n.id) AS conn_count,
              (SELECT count(*) FROM public.context_member cm
                 JOIN public.context c ON c.id = cm.context_id
                 WHERE cm.node_id = n.id AND c.scope = 'self_loop') AS self_loop_count,
              (SELECT count(*) FROM public.context_member cm
                 JOIN public.context c ON c.id = cm.context_id
                 WHERE cm.node_id = n.id AND c.scope = 'higher_dim') AS higher_dim_count
            FROM public.node n
            WHERE n.track = 'dynamic' AND n.archived_at IS NULL
              AND n.deleted_at IS NULL
            """
        )
        out = []
        for r in cur.fetchall():
            iv = r["review_interval"]
            bi = r["baseline_interval"]
            out.append(SchedulableNode(
                id=r["id"], track=r["track"], title=r["title"], content=r["content"],
                captured=bool(r["captured"]), conn_count=int(r["conn_count"]),
                self_loop_count=int(r["self_loop_count"]),
                higher_dim_count=int(r["higher_dim_count"]),
                interval_days=(iv.total_seconds() / 86400.0) if iv is not None else None,
                baseline_days=(bi.total_seconds() / 86400.0) if bi is not None else None,
                source=r["interval_source"], archived=bool(r["archived"]),
                decay_score=float(r["decay_score"]),
            ))
        return out

    def load_metric_inputs(self) -> MetricInputs:
        """复利度量快照（P5.2）：单游标多查询捞出普通数据，纯函数度量只吃此快照。"""
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            """
            SELECT id, track, COALESCE(decay_score, 0) AS decay,
                   (archived_at IS NOT NULL) AS archived
            FROM public.node
            """
        )
        nodes = [(r["id"], r["track"], float(r["decay"]), bool(r["archived"]))
                 for r in cur.fetchall()]
        cur.execute("SELECT src, dst, kind FROM public.edge")
        edges = [(r["src"], r["dst"], r["kind"]) for r in cur.fetchall()]
        cur.execute("SELECT evidence_refs FROM public.meta_claim "
                    "WHERE evidence_refs IS NOT NULL")
        claim_evidence = [list(r["evidence_refs"]) for r in cur.fetchall()]
        cur.execute(
            "SELECT ma.evidence_refs FROM public.modeling_artifact ma "
            "JOIN public.transform t ON t.id = ma.produced_by "
            "WHERE t.kind = 'combine' AND ma.evidence_refs IS NOT NULL"
        )
        artifact_evidence = [list(r["evidence_refs"]) for r in cur.fetchall()]
        cur.execute("SELECT cited_claim_id FROM public.citation")
        citations = [r["cited_claim_id"] for r in cur.fetchall()]
        return MetricInputs(
            nodes=nodes, edges=edges, claim_evidence=claim_evidence,
            artifact_evidence=artifact_evidence, citations=citations,
        )

    def revert_interval_transform(self, transform_id: UUID) -> int:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT node_id, old_days FROM public.interval_adjustment "
            "WHERE produced_by=%s::uuid ORDER BY created_at DESC",
            (str(transform_id),),
        )
        changes = cur.fetchall()
        for r in changes:
            node_id, old_days = r["node_id"], r["old_days"]
            cur.execute(
                "UPDATE public.node SET review_interval=%s WHERE id=%s",
                (timedelta(days=float(old_days)) if old_days is not None else None,
                 str(node_id)),
            )
        cur.execute("DELETE FROM public.transform WHERE id=%s::uuid", (str(transform_id),))
        self._conn.commit()
        return len(changes)

    def assemble_context(
        self, scope: str, node_ids, title=None, weight: float = 1.0
    ) -> tuple[UUID, UUID]:
        if scope not in ("self_loop", "higher_dim"):
            raise ValueError(f"invalid scope: {scope}")
        tid = self.record_transform(
            "context_assembly", {"scope": scope, "node_ids": [str(n) for n in node_ids]}
        )
        ctx = self.contexts.save(Context(scope=scope, title=title, produced_by=tid))
        for nid in node_ids:
            self.contexts.add_member(ctx.id, nid, weight, produced_by=tid)
        return (ctx.id, tid)

    def revert_assembly(self, transform_id: UUID) -> int:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT count(*) AS n FROM public.context WHERE produced_by=%(tid)s::uuid",
            dict(tid=str(transform_id)),
        )
        n = cur.fetchone()["n"]
        cur.execute(
            "DELETE FROM public.transform WHERE id=%(tid)s::uuid",
            dict(tid=str(transform_id)),
        )
        self._conn.commit()
        return n

    def discover_higher_dim(self, seed_node_id, k: int = 5,
                            column: str = "embedding_4096") -> list:
        """T4.1 k 近邻；默认走 qwen3 4096d 生产召回列（R18 / D4）。

        列名只允许白名单两列，避免把 768d 的旧阈值/尺度硬套到 4096d；
        q.{col} IS NOT NULL 保证种子无向量时返回空而非整表乱序。
        """
        if column not in ("embedding", "embedding_4096"):
            raise ValueError(f"invalid embedding column: {column!r}")
        col = column
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            f"""
            SELECT n.id, n.title, 1 - (n.{col} <=> q.{col}) AS sim
            FROM public.node n,
                 (SELECT {col} FROM public.node WHERE id=%(sid)s::uuid) q
            WHERE n.id <> %(sid)s::uuid AND n.{col} IS NOT NULL
              AND q.{col} IS NOT NULL
              AND n.archived_at IS NULL AND n.deleted_at IS NULL
            ORDER BY n.{col} <=> q.{col}
            LIMIT %(k)s
            """,
            dict(sid=str(seed_node_id), k=k),
        )
        return cur.fetchall()

    def citation_counts(self) -> dict:
        """P5.1 产物浏览：claim_id -> 被引用次数（citation 表聚合，D3/T6.2）。"""
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT cited_claim_id, count(*) AS n FROM public.citation "
            "GROUP BY cited_claim_id"
        )
        return {r["cited_claim_id"]: int(r["n"]) for r in cur.fetchall()}

    def append_deletion_audit(self, event) -> object:
        from .models import DeletionAudit
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "INSERT INTO public.node_deletion_audit "
            "(node_id, title, tombstoned_at, event_kind, deleted_at, ttl_days, operator, reason) "
            "VALUES (%(nid)s, %(title)s, %(ts)s, %(kind)s, %(deleted)s, %(ttl)s, %(op)s, %(reason)s) "
            "RETURNING id, created_at",
            dict(nid=event.node_id, title=event.title, ts=event.tombstoned_at,
                 kind=event.event_kind, deleted=event.deleted_at, ttl=event.ttl_days,
                 op=event.operator, reason=event.reason),
        )
        r = cur.fetchone()
        self._conn.commit()
        return DeletionAudit(
            id=r["id"], node_id=event.node_id, title=event.title,
            tombstoned_at=event.tombstoned_at, event_kind=event.event_kind,
            deleted_at=event.deleted_at, ttl_days=event.ttl_days,
            operator=event.operator, reason=event.reason, created_at=r["created_at"],
        )

    def node_citation_count(self, node_id) -> int:
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT count(*) AS n FROM public.citation WHERE citing_node_id=%(nid)s",
            dict(nid=node_id),
        )
        return int(cur.fetchone()["n"])

    def last_purge_at(self):
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT max(deleted_at) AS t FROM public.node_deletion_audit "
            "WHERE event_kind='purge'"
        )
        return cur.fetchone()["t"]

    def purge_node(self, node_id) -> None:
        # FK ON DELETE CASCADE 自动清 node_history/edge/context_member/citation/
        # interval_adjustment/proposal_log/review_queue；attention_observation 按天聚合不动。
        self.nodes.hard_delete(node_id)

    def list_deletion_audit(self, node_id) -> list:
        from .models import DeletionAudit
        cur = self._conn.cursor(row_factory=dict_row)
        cur.execute(
            "SELECT * FROM public.node_deletion_audit WHERE node_id=%(nid)s ORDER BY created_at",
            dict(nid=node_id),
        )
        return [
            DeletionAudit(
                id=r["id"], node_id=r["node_id"], title=r["title"],
                tombstoned_at=r["tombstoned_at"], event_kind=r["event_kind"],
                deleted_at=r["deleted_at"], ttl_days=r["ttl_days"],
                operator=r["operator"], reason=r["reason"], created_at=r["created_at"],
            ) for r in cur.fetchall()
        ]

    def clear_all(self) -> None:
        """测试用：清空所有领域表（保留 schema）。"""
        cur = self._conn.cursor(row_factory=dict_row)
        for t in ("node_deletion_audit", "llm_call_score", "attention_observation",
                  "review_queue", "task_queue", "context_member", "context", "edge",
                  "citation", "modeling_artifact", "meta_claim", "node_history",
                  "node", "transform"):
            cur.execute(f"DELETE FROM public.{t}")
        self._conn.commit()

    def rollback(self) -> None:
        """丢弃当前 aborted transaction（见 protocols.Storage.rollback 背景）。"""
        self._conn.rollback()
