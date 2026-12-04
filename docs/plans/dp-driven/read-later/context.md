# read-later · dp 上下文（durable）

> 承载 PRD `docs/prds/read-later-prd.md` 的「完善 → 细化 → 实现」任务。本文件是 dp-driven
> 载体的 durable 语料，sqlite 载体仅为过程燃料。

## 目标（destination）

把 read-later 场景做成 M1 闭环：ingest → /browse 浏览 → daily 回看候选 → 标记阅读进度。
对应 PRD 三项 P0：

- **R1** 单节点详情端点 `GET /browse/api/{node_id}`：完整 content + track/decay/interval +
  版本链摘要；tombstoned→404。
- **R2** 阅读状态位：node 轻量派生列（unread/read[/studied]），走 `mark_reviewed` 同款
  轻量路径（不 bump `tx_from`、不写 `node_history`），Web 人环 + 可选 CLI，`/browse` 与详情端点透出。
- **R3** 回看候选输出：`zkc daily` 末尾 `revisit` 块 + `/browse?mode=review-later`；
  static（未读优先，created_at 新→旧）∪ dynamic 到期，受 cap；只读投影，不改 due/decay 语义。

## 关键现状锚点（2026-12-03 HEAD）

- `Node` dataclass 无阅读态字段（`models.py`）；`mark_reviewed`/`archive` 是轻量派生更新范式
  （`pg.py:432/448`、`memory.py:272/279`）——R2 须复刻。
- `save()` 的 node fresh-node INSERT 列清单被 Rust `capture_domain.rs` 逐字节镜像（parity 陷阱）：
  **R2 新列默认走「仅加 DB 列 + DEFAULT，不入 INSERT/UPDATE SET」**，使 fresh node 取默认值，
  避免触动 capture 双实现金标。
- `history()` 显式列清单（`pg.py:191`）不含 embedding_4096 派生列——R2 列同理不入历史。
- `daily` 命令在 `cli.py:130`，调 `record_daily_observation_auto`（`review.py:271`）；R3 在其后追加只读 `revisit`。
- browse 检索 payload 在 `browse.py:153`（snippet[:80]，无详情端点）。

## 开放决策（待 zj 拍板，见 PRD §6）

- D1 R2 阅读状态：两态（unread/read）还是三态（+studied）？标记入口 Web 为主 / CLI 也要？
- D2 R1 详情端点对 archived（非墓碑）节点：直接按 id 取仍返回，还是也 404？
- D3 R3 每日 cap 取值；候选源是否纳入 4096 向量近邻（或先纯时间序）。
