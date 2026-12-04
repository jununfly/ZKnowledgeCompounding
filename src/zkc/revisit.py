"""ZKC · read-later 回看领域的纯函数层（read-later PRD R1/R2/R3）。

本模块刻意**不 import fastapi**（对齐 finding 26：领域逻辑脱离 web 栈），
既可被 `zkc.web.browse` 路由复用，也可被 `zkc.cli`（daily / read）直接调用。

承载 read-later 场景三个只读/轻量写入口：
  - ``node_detail_view``  R1 单节点详情（全文 + 调度字段 + 版本链摘要）
  - ``mark_read``         R2 标记阅读进度（走 repository 轻量写闸，非摄入）
  - ``revisit_candidates`` R3 回看候选（纯只读投影，不改 due/decay 语义）

护栏（PRD §7.4 / 护栏 F-PARITY）：``mark_read`` 是唯一阅读态写入口，下沉 repository
``nodes.mark_read``（轻量派生：不 bump tx_from、不写 node_history）；本层绝不直连 SQL。
"""
from __future__ import annotations

from datetime import datetime, timezone
from typing import Optional
from uuid import UUID

from zkc.repository.models import READING_STATES

# R3 每日回看候选条数上限（cap）—— PRD §6 决策 3（默认 20，zj 可覆盖）。
REVISIT_CAP_DEFAULT = 20
# static 轨候选扫描窗口（未读优先排序前，先取足量近邻，再截断到 cap）。
_REVISIT_STATIC_SCAN = 200


class NodeNotFound(Exception):
    """R1 详情端点：节点不存在或已墓碑（全功能不可见，ADR-0013）。Web 层映射为 404。"""


def _as_uuid(node_id) -> UUID:
    return node_id if isinstance(node_id, UUID) else UUID(str(node_id))


def _iv_days(node) -> Optional[float]:
    return (node.review_interval.total_seconds() / 86400.0
            if node.review_interval is not None else None)


# ---------------------------------------------------------------- R1 单节点详情

def node_detail_view(store, node_id) -> dict:
    """取单节点完整详情（全文 + 调度字段 + 版本链摘要）。

    - 节点不存在，或已墓碑（``deleted_at`` 非空，全功能不可见）→ ``NodeNotFound``（Web→404）。
    - 已归档（``archived_at`` 非空，非墓碑）→ 仍可直取，附 ``archived=true`` 标记
      （PRD §6 决策 2：贴合「归档=小概率按 id 仍可查」）。
    - 版本链摘要：``history`` 条数 + 最近一次版本时刻，不整包下发历史正文。
    """
    node = store.nodes.get(_as_uuid(node_id))
    if node is None or node.deleted_at is not None:
        raise NodeNotFound(f"node {node_id} not found or tombstoned")
    versions = store.nodes.history(node.id)
    last_tx = versions[-1].tx_from if versions else None
    return {
        "id": str(node.id),
        "title": node.title,
        "content": node.content,               # 全文（非 snippet）
        "track": node.track,
        "decay_score": round(node.decay_score or 0.0, 3),
        "review_interval_days": _iv_days(node),
        "interval_source": node.interval_source,
        "reading_state": node.reading_state,    # R2 透出
        "archived": node.archived_at is not None,
        "created_at": node.created_at.isoformat() if node.created_at else None,
        "last_reviewed_at": (node.last_reviewed_at.isoformat()
                             if node.last_reviewed_at else None),
        "history": {
            "version_count": len(versions),
            "last_tx_from": last_tx.isoformat() if last_tx else None,
        },
    }


# ---------------------------------------------------------------- R2 标记阅读进度

def mark_read(store, node_id, state: str,
              now: Optional[datetime] = None) -> dict:
    """标记阅读进度（unread/read/studied）。走 repository 轻量写闸，非摄入。

    - ``state`` 必须 ∈ ``READING_STATES``，否则 ValueError（不猜、不默认）。
    - 节点不存在或已墓碑 → ``NodeNotFound``（墓碑不可见，不得改其阅读态）。
    - 下沉 ``store.nodes.mark_read``（轻量派生：不 bump tx_from、不写 node_history）。
    """
    if state not in READING_STATES:
        raise ValueError(f"state 必须 ∈{READING_STATES}，收到 {state!r}")
    now = now or datetime.now(timezone.utc)
    nid = _as_uuid(node_id)
    node = store.nodes.get(nid)
    if node is None or node.deleted_at is not None:
        raise NodeNotFound(f"node {node_id} not found or tombstoned")
    store.nodes.mark_read(nid, state, now)
    updated = store.nodes.get(nid)
    return {"node_id": str(nid), "reading_state": updated.reading_state,
            "changed": updated.reading_state == state}


# ---------------------------------------------------------------- R3 回看候选（只读）

def revisit_candidates(store, *, now: Optional[datetime] = None,
                       cap: int = REVISIT_CAP_DEFAULT) -> dict:
    """回看候选：static 轨（未读优先，created_at 新→旧）∪ dynamic 轨已到期条目。

    **纯只读投影**：只读 node 列（search / list_due_for_review），不调 refresh_decay、
    不改 due/decay/interval 语义（PRD §2 R3 验收「候选只读不写」）。
    排序：static 未读 → dynamic 到期 → static 已读，按 id 去重后截断到 ``cap``。
    """
    now = now or datetime.now(timezone.utc)
    statics = store.nodes.search(track="static", order="created_desc",
                                 limit=_REVISIT_STATIC_SCAN)
    static_unread = [n for n in statics if n.reading_state == "unread"]
    static_read = [n for n in statics if n.reading_state != "unread"]
    dyn_due = store.nodes.list_due_for_review(now)   # 读已物化 due 集合（不刷新）

    seen: set = set()
    ordered: list = []
    for n in static_unread + list(dyn_due) + static_read:
        if n.id in seen:
            continue
        seen.add(n.id)
        ordered.append(n)
    items = ordered[:cap]
    return {
        "cap": cap,
        "count": len(items),
        "items": [{
            "id": str(n.id),
            "title": n.title,
            "track": n.track,
            "reading_state": n.reading_state,
            "decay_score": round(n.decay_score or 0.0, 3),
            "created_at": n.created_at.isoformat() if n.created_at else None,
        } for n in items],
    }
