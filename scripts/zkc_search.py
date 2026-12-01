"""ZKC · 检索的对外契约入口（search A 路径的原始侧 / app-record 入口）。

结构化检索（R18「结构化为主」）的稳定 JSON 输出，供前端/管道与 Rust A 路径对齐：

    python3 scripts/zkc_search.py --json --storage pg --track dynamic --order created_desc --limit 10
    python3 scripts/zkc_search.py --json --storage memory
    ZKC_PG_DSN=... python3 scripts/zkc_search.py --json --q shared --decay-min 0.5

契约（deterministic，sqlx 侧须逐字节复现）：
  {"hits":[{"id","title","content","track","decay_score","created_at","source","sim"}...],
   "structured_count":int, "embedding_count":int, "degraded":bool, "degrade_reason":str|null}

刻意约束，避免已知编码/浮点雷区：
  - 结构化-only：不注入 encoder，故 embedding 候选召回分支恒空、degraded=false（余弦/双列属另一 A 路径）。
  - decay_score 统一 round(…,4)：PG `real`(float32) 直读会得到 0.8999999761581421 之类噪声（见
    metrics_report 同类踩坑），按 4 位收敛成与原实现「显示值」一致的确定数。
  - created_at 用 aware UTC datetime.isoformat()（形如 ...+00:00）；null 透传 null。
  - 字段顺序固定（dict 插入序 = JSON 序），键序即契约。
"""
from __future__ import annotations

import argparse
import json
import os
import sys
from datetime import timezone

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc import search as SE
from zkc.repository import get_storage

# Fixed UTC format; byte-matches the sqlx A-path's
# `to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS') || '+00:00'`, and is immune
# to session-timezone / microsecond drift that `.isoformat()` would leak.
_UTC_FMT = "%Y-%m-%dT%H:%M:%S+00:00"


def _node_dict(n) -> dict:
    ca = n.created_at.astimezone(timezone.utc).strftime(_UTC_FMT) if n.created_at is not None else None
    return {
        "id": str(n.id),
        "title": n.title,
        "content": n.content,
        "track": n.track,
        "decay_score": round(n.decay_score or 0.0, 4),
        "created_at": ca,
    }


def run_search(store, *, q, track, decay_min, decay_max, include_archived, order, limit) -> dict:
    res = SE.search(
        store, q=q, track=track, decay_min=decay_min, decay_max=decay_max,
        include_archived=include_archived, order=order, limit=limit,
    )
    return {
        "hits": [{**_node_dict(h.node), "source": h.source, "sim": h.sim} for h in res["hits"]],
        "structured_count": res["structured_count"],
        "embedding_count": res["embedding_count"],
        "degraded": res["degraded"],
        "degrade_reason": res["degrade_reason"],
    }


def run_search_embedding(store, *, vector, k, include_archived, column) -> dict:
    # Direct pg.py `search_by_embedding` (`<=>`) path — bypasses the encoder, which stays the
    # external-service seam. sim is the cosine (1 - distance) rounded to 4 for stable parity.
    hits = store.nodes.search_by_embedding(
        vector, k=k, include_archived=include_archived, column=column,
    )
    return {
        "hits": [{"id": str(n.id), "sim": round(sim, 4)} for n, sim in hits],
        "count": len(hits),
    }


def run_search_merge(store, *, q, track, decay_min, decay_max, include_archived, order,
                     limit, k, column, encoder_vector, encoder_fail) -> dict:
    """sA1（ADR-0021）：驱动生产 search.search 的**双路 merge**，encoder 为 canned 替身。

    固化缝 = ADR-0021 的「provider 出参化」：向量/抛错行为由参数给定，
    真 encoder 不参与录制；生产 domain 代码零改动（oracle 不变式安全）。
    sim round(,4) 与 sqlx 侧 round(::numeric,4)::float8 对齐（既有 run_embedding 口径）。
    """
    from zkc.encoder import EncoderError

    if encoder_fail is not None:
        def encoder(_texts):
            raise EncoderError(encoder_fail)
    elif encoder_vector is not None:
        vec = json.loads(encoder_vector)

        def encoder(_texts):
            return [vec]  # canned：任意 q → 固定向量（录制输入集上的确定性）
    else:
        encoder = None  # 未注入 → 降级分支不触发，仅结构化（q 有值也跳过 embedding）

    res = SE.search(
        store, q=q, track=track, decay_min=decay_min, decay_max=decay_max,
        include_archived=include_archived, order=order, limit=limit,
        encoder=encoder, k=k, column=column,
    )
    return {
        "hits": [
            {**_node_dict(h.node), "source": h.source,
             "sim": None if h.sim is None else round(h.sim, 4)}
            for h in res["hits"]
        ],
        "structured_count": res["structured_count"],
        "embedding_count": res["embedding_count"],
        "degraded": res["degraded"],
        "degrade_reason": res["degrade_reason"],
    }


def main() -> None:
    ap = argparse.ArgumentParser(description="ZKC 结构化检索（JSON 契约）")
    ap.add_argument("--storage", default=None, help="pg（默认经 get_storage）或 memory")
    ap.add_argument("--json", action="store_true", help="JSON 输出（契约默认即 JSON）")
    ap.add_argument("--q", default=None)
    ap.add_argument("--track", default=None)
    ap.add_argument("--decay-min", dest="decay_min", type=float, default=None)
    ap.add_argument("--decay-max", dest="decay_max", type=float, default=None)
    ap.add_argument("--include-archived", dest="include_archived", action="store_true")
    ap.add_argument("--order", default="created_desc",
                    choices=["created_desc", "created_asc", "decay_desc"])
    ap.add_argument("--mode", default="structured",
                    choices=["structured", "embedding", "merge"],
                    help="structured=过滤排序；embedding=pgvector `<=>` 余弦 top-k；"
                         "merge=search.search 双路 + canned encoder（sA1）")
    ap.add_argument("--encoder-vector", dest="encoder_vector", default=None,
                    help="merge 模式 canned 向量（JSON list[float]）")
    ap.add_argument("--encoder-fail", dest="encoder_fail", default=None,
                    help="merge 模式 canned EncoderError 文案（给定则 encoder 抛错）")
    ap.add_argument("--vector", default=None, help="embedding 模式查询向量（JSON list[float]）")
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("--column", default="embedding", choices=["embedding", "embedding_4096"])
    ap.add_argument("--limit", type=int, default=50)
    args = ap.parse_args()

    store = get_storage(args.storage or os.environ.get("ZKC_STORAGE", "pg"))
    if args.mode == "merge":
        out = run_search_merge(
            store, q=args.q, track=args.track, decay_min=args.decay_min,
            decay_max=args.decay_max, include_archived=args.include_archived,
            order=args.order, limit=args.limit, k=args.k, column=args.column,
            encoder_vector=args.encoder_vector, encoder_fail=args.encoder_fail,
        )
    elif args.mode == "embedding":
        if not args.vector:
            raise SystemExit("--mode embedding requires --vector")
        out = run_search_embedding(
            store, vector=json.loads(args.vector), k=args.k,
            include_archived=args.include_archived, column=args.column,
        )
    else:
        out = run_search(
            store, q=args.q, track=args.track, decay_min=args.decay_min, decay_max=args.decay_max,
            include_archived=args.include_archived, order=args.order, limit=args.limit,
        )
    print(json.dumps(out, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
