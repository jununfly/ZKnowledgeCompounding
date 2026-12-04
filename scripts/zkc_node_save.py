"""ZKC · node 版本链写面 + OCC 冲突路径（pg.py 写面）的 A 路径原始侧契约入口。

process-only（非生产 transport），模式同 zkc_review_queue.py --mode resolve：在 seed 库上
直接驱动生产 repository（get_storage("pg")），随后以确定性投影把「版本链写入 / 轻量派生 /
严格 OCC 冲突」变成 stdout 可观察——dump.sh 不含 node_history，stdout 投影是唯一可比较面。

modes:
  save    --node-id U --title T [--content C] [--times 2]
          pg.py:85 _locked_snapshot 的 FOR UPDATE → node_history 快照（tx_to=clock_timestamp()）
          → version_seq+1 + tx_from=clock_timestamp() 的 OCC UPDATE，`--times N` 连续写。
  decay   --node-id U --decay F [--expect-version N]
          pg.py:331 update_decay 轻量派生路径：不写 node_history、不 bump tx_from，仅自增
          version_seq。--expect-version 传入时做严格 OCC：版本未命中 → ConcurrentModification。
  interval --node-id U --interval-seconds S --interval-source SRC [--expect-version N]
          pg.py:362 set_interval 事实路径：先 _locked_snapshot 快照入历史再 UPDATE，
          --expect-version 未命中 → ConcurrentModification（事务回滚，快照不入历史）。
   reviewed --node-id U [--times 2]
           pg.py:432 mark_reviewed 轻量路径：last_reviewed_at=at, decay_score=0，不入历史、
           不 bump tx_from（tk3）。
   read --node-id U --state read|studied|unread [--times 2]
           read-later R2 · pg.py:460 mark_read 轻量路径：reading_state=state，version_seq 每次
           自增（无幂等守卫），不入历史、不 bump tx_from。--state 决定写入值；投影额外透出
           reading_state（该列非 dump 列 ⇒ 写入面唯一可观察处即 stdout 投影）。
   archive --node-id U [--times 2]
          pg.py:448 archive 轻量路径 + 幂等守卫（archived_at IS NULL）：二次调用 no-op、
          version_seq 不再自增（tk3）。
  embedding --node-id U --column embedding|embedding_4096 [--lead N]
          pg.py:281 set_embedding_column：白名单校验（非法列 → ValueError）、FOR UPDATE、
          无 OCC 守卫的轻量派生列写（tk3）；向量取 [lead,1,0,…] 确定形。
          节点不存在 → KeyError（pg.py:296）。
  assembly --scope self_loop|higher_dim --node-ids U1,U2 [--title T] [--weight F]
          pg.py:1272 assemble_context + revert_assembly 组合（tk4）：scope 校验（非法 →
          ValueError，先于任何写）、record_transform('context_assembly') → context 插入
          → add_member ×N；随后 revert_assembly(tid)。计数投影锁定级联语义：
          produced_by 对 transform ON DELETE CASCADE ⇒ revert 后 contexts/members 归零。
  audit --node-id U --title T --kind tombstone|restore|purge --ttl N --operator O [--reason R]
          pg.py:1334 append_deletion_audit：审计行插入（node_id 刻意无 FK）+ 计数投影。
  purge --node-id U
          pg.py:1371 purge_node → hard_delete：DELETE node，FK CASCADE 清关联表；
          投影 nodes/edges/history/members 余量（tk4）。
  history --node-id U [--times N] [--title T]
          pg.py:187 history 双时态版本链读（读路径收敛 rA1）：可选先 save N 次（生产
          写路径造链），随后 history() 读——投影按返回序（ORDER BY tx_from）列
          version_seq/title；时间戳不穿契约。缺节点 → 空链（pg.py 无错误）。
  bytrack --track dynamic|static
          pg.py:207 list_by_track 读（rA1）：投影按 id 排序（Python 侧无 ORDER BY，
          结果序未定义，两侧投影统一排序后比较）。
  schedulable
          pg.py:1176 load_schedulable 复合读（rA2）：captured（meta_claim/modeling_artifact
          EXISTS）、conn_count、self_loop/higher_dim context 计数、interval/baseline 天数
          （EXTRACT(epoch)/86400 对齐 timedelta.total_seconds()/86400）。无 ORDER BY ⇒
          两侧投影统一按 id 排序。decay_score 走 ::text 往返（real 精度坑）。

投影契约：{"node_id", "mode", "version_seq", "history_len", …}
  - decay: 另含 decay_score / interval_source（读回，验证列被写）
  - history_len 是关键可观察量：轻量路径恒 0 增长；冲突回滚时快照不计入。
节点不存在 → {"error": "ValueError: node <id> not found"}，exit 1。
冲突 → {"error": "ConcurrentModification: <msg>"}，exit 1（版本号保持原值可从投影读出）。
时间戳（tx_from/tx_to/clock_timestamp）从不穿过 stdout 契约。
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import sys
from uuid import UUID

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc.repository import get_storage
from zkc.repository.errors import ConcurrentModification


def _projection(store, node_id: UUID, mode: str, error: str | None = None) -> dict:
    node = store.nodes.get(node_id)
    hist = store.nodes.history(node_id)
    out: dict = {
        "node_id": str(node_id),
        "mode": mode,
        "version_seq": node.version_seq,
        "history_len": len(hist),
        "decay_score": node.decay_score,
        "interval_source": node.interval_source,
    }
    if mode == "read":
        # read-later R2: reading_state is the write's only stdout-observable column
        # (not in dump.sh ⇒ effects stay seeded-baseline; parity is locked here).
        out["reading_state"] = node.reading_state
    if error is not None:
        out["error"] = error
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description="ZKC node 写面契约（JSON）")
    ap.add_argument("--mode", default="save",
                    choices=["save", "decay", "interval", "reviewed", "read", "archive",
                             "embedding", "assembly", "audit", "purge",
                             "history", "bytrack", "schedulable",
                             "ctx-members", "ctx-for-node", "misc-reads", "attn-reads"])
    ap.add_argument("--node-id", dest="node_id", required=True)
    ap.add_argument("--title", default=None)
    ap.add_argument("--content", default=None)
    ap.add_argument("--times", type=int, default=None)
    ap.add_argument("--decay", type=float, default=None)
    ap.add_argument("--interval-seconds", dest="interval_seconds", type=int, default=None)
    ap.add_argument("--interval-source", dest="interval_source", default="replay")
    ap.add_argument("--expect-version", dest="expect_version", type=int, default=None)
    ap.add_argument("--state", default="read")
    ap.add_argument("--column", default="embedding")
    ap.add_argument("--lead", type=int, default=9)
    ap.add_argument("--at", default="2026-05-01T00:00:00+00")
    ap.add_argument("--scope", default="self_loop")
    ap.add_argument("--node-ids", dest="node_ids", default="")
    ap.add_argument("--ttl", type=int, default=None)
    ap.add_argument("--operator", default="sweep")
    ap.add_argument("--kind", default="purge")
    ap.add_argument("--weight", type=float, default=1.0)
    ap.add_argument("--track", default="dynamic")
    ap.add_argument("--k", type=int, default=3)
    ap.add_argument("--cutoff", default="2026-12-01T00:00:00+00")
    ap.add_argument("--at-deleted", dest="at_deleted", default="2026-06-02T00:00:00+00")
    ap.add_argument("--reason", default=None)
    args = ap.parse_args()

    store = get_storage("pg")
    node_id = UUID(args.node_id)
    # 预检只用于节点写面 mode；embedding 缺节点 KeyError 由生产抛（pg.py:296），
    # audit 的 node_id 刻意无 FK、purge 对缺节点静默 no-op（pg.py hard_delete 语义）。
    if args.mode in ("save", "decay", "interval", "reviewed", "read", "archive") \
            and store.nodes.get(node_id) is None:
        print(json.dumps(
            {"error": f"ValueError: node {args.node_id} not found"},
            ensure_ascii=False, indent=2))
        return 1

    if args.mode == "save":
        node = store.nodes.get(node_id)
        for _ in range(args.times if args.times is not None else 1):
            node.title = args.title
            node.content = args.content
            node = store.nodes.save(node)  # OCC：version_seq 校验 + 历史快照（生产路径）
        hist = store.nodes.history(node_id)
        hist.sort(key=lambda n: n.version_seq)
        out = {
            "node_id": args.node_id,
            "version_seq": node.version_seq,
            "history": [{"version_seq": h.version_seq, "title": h.title} for h in hist],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "decay":
        err: str | None = None
        try:
            store.nodes.update_decay(node_id, args.decay, args.expect_version)
        except ConcurrentModification as exc:
            err = f"ConcurrentModification: {exc}"
        out = _projection(store, node_id, "decay", err)
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 1 if err else 0

    if args.mode == "reviewed":
        at = datetime.datetime.fromisoformat(args.at)
        for _ in range(max(1, args.times)):
            store.nodes.mark_reviewed(node_id, at)
        print(json.dumps(_projection(store, node_id, "reviewed"),
                         ensure_ascii=False, indent=2))
        return 0

    if args.mode == "read":
        # read-later R2: mark_read 轻量派生写（无幂等守卫 ⇒ times 每次都自增 version_seq）。
        # pg.py mark_read 收 at 但不入 SQL（阅读进度非时间戳事实），与此一致。
        at = datetime.datetime.fromisoformat(args.at)
        for _ in range(max(1, args.times)):
            store.nodes.mark_read(node_id, args.state, at)
        print(json.dumps(_projection(store, node_id, "read"),
                         ensure_ascii=False, indent=2))
        return 0

    if args.mode == "archive":
        at = datetime.datetime.fromisoformat(args.at)
        for _ in range(max(1, args.times)):
            store.nodes.archive(node_id, at)  # 二次调用：幂等守卫 no-op
        print(json.dumps(_projection(store, node_id, "archive"),
                         ensure_ascii=False, indent=2))
        return 0

    if args.mode == "embedding":
        # 白名单/缺节点错误都交给生产 pg.py 抛（oracle 原语义），本 harness 只做字面包装。
        # 生产签名收 list[float]，pg.py::_vec_to_sql 以 repr(float(x)) 拼文本（9.0/1.0/0.0）。
        dim = 768 if args.column == "embedding" else 4096
        vec = [float(args.lead), 1.0] + [0.0] * (dim - 2)
        try:
            store.nodes.set_embedding_column(node_id, args.column, vec)
        except KeyError:
            print(json.dumps(
                {"error": f"KeyError: node not found: {args.node_id}"},
                ensure_ascii=False, indent=2))
            return 1
        except ValueError as exc:
            print(json.dumps(
                {"error": f"ValueError: {exc}"},
                ensure_ascii=False, indent=2))
            return 1
        print(json.dumps(_projection(store, node_id, "embedding"),
                         ensure_ascii=False, indent=2))
        return 0

    def _counts() -> dict:
        cur = store._conn.cursor()
        out = {}
        for t in ("context", "context_member", "transform", "node", "edge",
                  "node_history", "node_deletion_audit"):
            cur.execute(f"SELECT count(*) FROM public.{t}")
            out[t] = int(cur.fetchone()[0])
        return out

    if args.mode == "assembly":
        node_ids = [UUID(x) for x in args.node_ids.split(",") if x]
        try:
            ctx_id, tid = store.assemble_context(  # facade 方法（pg.py:1272）
                args.scope, node_ids, args.title, args.weight)
        except ValueError as exc:
            print(json.dumps({"error": f"ValueError: {exc}"},
                             ensure_ascii=False, indent=2))
            return 1
        before = _counts()
        reverted = store.revert_assembly(tid)
        out = {
            "mode": "assembly",
            "before": before,
            "reverted": reverted,
            "after": _counts(),
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "audit":
        from zkc.repository.models import DeletionAudit
        at = datetime.datetime.fromisoformat(args.at)
        at_deleted = datetime.datetime.fromisoformat(args.at_deleted)
        store.append_deletion_audit(DeletionAudit(
            node_id=node_id, title=args.title, tombstoned_at=at,
            event_kind=args.kind, deleted_at=at_deleted,
            ttl_days=args.ttl, operator=args.operator, reason=args.reason or None,
        ))
        audits = store.list_deletion_audit(node_id)
        out = {
            "mode": "audit",
            "node_id": args.node_id,
            "audits": len(audits),
            "kinds": [a.event_kind for a in audits],
            "operators": [a.operator for a in audits],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "purge":
        store.purge_node(node_id)  # hard_delete：FK CASCADE 清关联表
        out = {"mode": "purge", "node_id": args.node_id, **_counts()}
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "history":
        # 可选先走生产写路径造链（resolve-then-list 组合同款），再读双时态版本链。
        for _ in range(max(0, args.times or 0)):
            node = store.nodes.get(node_id)
            node.title = args.title
            node.content = args.content
            store.nodes.save(node)
        versions = store.nodes.history(node_id)  # 缺节点 → 空链（pg.py 无错误）
        out = {
            "node_id": args.node_id,
            "mode": "history",
            "count": len(versions),
            "versions": [
                {"version_seq": v.version_seq, "title": v.title} for v in versions
            ],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "bytrack":
        rows = store.nodes.list_by_track(args.track)
        out = {
            "mode": "bytrack",
            "track": args.track,
            "count": len(rows),
            "ids": sorted(str(r.id) for r in rows),
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "schedulable":
        rows = store.load_schedulable()  # facade 方法（pg.py:1176）
        out = {
            "mode": "schedulable",
            "count": len(rows),
            "items": [
                {
                    "id": str(r.id),
                    "track": r.track,
                    "title": r.title,
                    "captured": r.captured,
                    "conn_count": r.conn_count,
                    "self_loop_count": r.self_loop_count,
                    "higher_dim_count": r.higher_dim_count,
                    "interval_days": r.interval_days,
                    "baseline_days": r.baseline_days,
                    "interval_source": r.source,
                    "archived": r.archived,
                    "decay_score": r.decay_score,
                }
                for r in sorted(rows, key=lambda x: str(x.id))
            ],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "ctx-members":
        node_ids = [UUID(x) for x in args.node_ids.split(",") if x]
        try:
            ctx_id, _tid = store.assemble_context(args.scope, node_ids, args.title, args.weight)
        except ValueError as exc:
            print(json.dumps({"error": f"ValueError: {exc}"}, ensure_ascii=False, indent=2))
            return 1
        members = store.contexts.list_members(ctx_id)  # pg.py:812，无 ORDER BY
        out = {
            "mode": "ctx-members",
            "count": len(members),
            "members": sorted(str(m) for m in members),
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "ctx-for-node":
        try:
            store.assemble_context(args.scope, [node_id], args.title, 1.0)
        except ValueError as exc:
            print(json.dumps({"error": f"ValueError: {exc}"}, ensure_ascii=False, indent=2))
            return 1
        ctxs = store.contexts.list_for_node(node_id)  # pg.py:820，无 ORDER BY
        out = {
            "mode": "ctx-for-node",
            "node_id": args.node_id,
            "count": len(ctxs),
            "contexts": sorted(
                (
                    {"scope": c.scope, "label": c.label, "title": c.title,
                     "version_seq": c.version_seq}
                    for c in ctxs
                ),
                key=lambda d: (d["scope"], d["title"] or ""),
            ),
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "misc-reads":
        # rA4 复合读面（pg.py 生产语义直驱）：tombstone 造态（走完整版本链 save 路径）
        # → list_tombstones_before；count_nodes_created_since；citation_counts（键排序）；
        # node_citation_count；append+list 审计；last_purge_at（时间戳只透 bool 存在性）；
        # discover_higher_dim（sim 经 psycopg real→float 往返）。列名非法 → ValueError。
        from zkc.repository.models import DeletionAudit
        at = datetime.datetime.fromisoformat(args.at)
        store.nodes.tombstone(node_id, at)  # 幂等；版本链路径（save 复刻）
        tombs = store.nodes.list_tombstones_before(
            datetime.datetime.fromisoformat(args.cutoff))
        cc = store.citation_counts()
        audit_at = datetime.datetime.fromisoformat(args.at_deleted)
        store.append_deletion_audit(DeletionAudit(
            node_id=node_id, title=args.title, tombstoned_at=at,
            event_kind="purge", deleted_at=audit_at,
            ttl_days=args.ttl, operator=args.operator, reason=args.reason or None))
        audits = store.list_deletion_audit(node_id)
        last_purge = store.last_purge_at()
        try:
            near = store.discover_higher_dim(node_id, args.k, args.column)
        except ValueError as exc:
            print(json.dumps({"error": f"ValueError: {exc}"},
                             ensure_ascii=False, indent=2))
            return 1
        out = {
            "mode": "misc-reads",
            "tombstones": sorted(str(t.id) for t in tombs),
            "created_since": store.nodes.count_nodes_created_since(
                datetime.datetime.fromisoformat("2026-01-01T00:00:00+00")),
            "citation_counts": {str(k): v for k, v in sorted(cc.items(), key=lambda x: str(x[0]))},
            "node_citations": store.node_citation_count(node_id),
            "audit_count": len(audits),
            "has_purge": last_purge is not None,
            "neighbors": [
                {"id": str(r["id"]), "title": r["title"], "sim": r["sim"]}
                for r in near  # ORDER BY distance 即返回序
            ],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    if args.mode == "attn-reads":
        # rA5 补测面（ADR-0018 原读路径清单的 attention/score 项）：写造 + 读回。
        # day 固定 2026-06-01（对 current_date-30 恒旧 ⇒ list_recent 恒空，录制可重放）。
        from datetime import date
        from zkc.repository.models import AttentionObservation, LLMCallScore
        d = date(2026, 6, 1)
        store.attention.record_observation(AttentionObservation(
            day=d, pushed=3, completed=2, queue_remaining=1, labeled_completed=2))
        obs = store.attention.get(d)
        recent = store.attention.list_recent(30)
        u2 = UUID("00000000-0000-0000-0000-000000000002")
        store.attention.record_proposal(d, "higher_dim", node_id)
        store.attention.record_proposal(d, "higher_dim_dismissed", u2)
        props = store.attention.count_proposals(d)
        dismissed = sorted(str(s) for s in store.attention.dismissed_seed_ids(d))
        store.scores.record(LLMCallScore(
            operation="distill", node_id=node_id, model="qwen3:4b",
            latency_ms=100.5, parse_ok=True, attempts=1, n_claims=2, n_citations=1))
        scores = store.scores.list_recent(50)
        out = {
            "mode": "attn-reads",
            "get": None if obs is None else {
                "day": obs.day.isoformat(), "pushed": obs.pushed,
                "completed": obs.completed, "queue_remaining": obs.queue_remaining,
                "labeled_completed": obs.labeled_completed,
            },
            "recent_count": len(recent),
            "proposals": props,
            "dismissed": dismissed,
            "scores": [
                {"operation": s.operation, "model": s.model,
                 "latency_ms": s.latency_ms, "parse_ok": s.parse_ok,
                 "attempts": s.attempts, "n_claims": s.n_claims,
                 "n_citations": s.n_citations}
                for s in scores
            ],
        }
        print(json.dumps(out, ensure_ascii=False, indent=2))
        return 0

    # interval（事实路径：快照 + tx_from bump + 严格 OCC）
    err = None
    try:
        store.nodes.set_interval(
            node_id,
            datetime.timedelta(seconds=args.interval_seconds),
            args.interval_source,
            "replay case",
            args.expect_version,
        )
    except ConcurrentModification as exc:
        err = f"ConcurrentModification: {exc}"
    out = _projection(store, node_id, "interval", err)
    print(json.dumps(out, ensure_ascii=False, indent=2))
    return 1 if err else 0


if __name__ == "__main__":
    raise SystemExit(main())
