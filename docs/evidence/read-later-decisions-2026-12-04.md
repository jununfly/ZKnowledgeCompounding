# read-later M1（R1 详情端点 / R2 阅读状态位 / R3 回看候选）· DP 逐字决策归档

> 来源：dp-driven 载体 `docs/plans/dp-driven/read-later/`（2026-12-04 closeout，步 3 删除后本文件为逐字决策留痕）。
> 一次性取证归档（evidence），不作 proof / 产品语义来源；语义结论权威 =
> [read-later PRD](../prds/read-later-prd.md) +
> ADR-0019 §二（`../zj-adr/0019-data-storage-rust-write-owner.md`）+
> `docs/architecture/ta-data-storage.md`（`authority-id: architecture.subsystem.data-storage`）。
> 护栏 **F-PARITY** 经 §5.3 promote 落此：其约束的**语义真相**在 `ta-data-storage.md`（已入册权威页），
> 本条是其**逐字护栏文本 + 实证证据**的 durable 归宿（closeout 后不随载体消失）。

## 载体概览（closeout 快照）

- destination: read-later M1 —— 完善 PRD → 细化实现方案 → 开始实现 R1/R2/R3。
- 规模：tasks 4（全部已完成）· tickets 12（含 tk11 R2 Rust A-path 收口票）· findings 4（3 observation 已处置 + 1 guardrail F-PARITY 常驻）· edges 8（全部 blocks）。
- §9 metrics（calibration state = uncalibrated，阈值待 #340 intake 汇集）：
  reflow_correctness **100%**（audit 16 项、violations 0）；orchestration_rounds 0；
  token 未录制；cohesion 无标注 plan；事件 22 = ticket_terminal 12 + plan_terminal 5 + membership 4 + reassign 1。
- 终局门：`make test` **712 OK**（skipped 3 = 环境门控 e2e）· `app replay` **252/252、fallback 0%**（基线 250 + 本 run 新增 2 案 `unit-node-light-read-*`）·
  `read-later` 套件 **22 OK**（含 PG parity）· `migrate upgrade/verify` 0012 sha 一致 · `check_invariant` 0 违规。
- 主链 commits：`5285a87..44cf037`（R1/R2/R3 实现 + R2 写面 Rust A-path 镜像，外科式剥离 foreign attention WIP）·
  `44cf037..57bdeb6`（`ta-data-storage.md` read-later R2 doc 增量 + 修正 line 54 过时措辞）。
- 完整 closeout 快照原件旁置留存（守 §5.2 后置条件）：
  [`read-later-process-summary-2026-12-04.md`](read-later-process-summary-2026-12-04.md)
  （tasks/blocks/membership/materialization 全表）·
  [`read-later-metrics-2026-12-04.md`](read-later-metrics-2026-12-04.md)
  （§9 五指标 + 事件计数 + 图概览）。

## D1 · R2 阅读状态：枚举集 + 标记入口（observation，已处置）

**决策（zj 拍板，2026-12-03）**：三态 `unread / read / studied`（+「细读」终点），Web 人环为主 + CLI `zkc read` 可选。

**落地**：
- `models.py`：`READING_STATES` 常量 + `Node.reading_state` 字段 + 取值校验。
- `migrations/0012_node_reading_state.{up,down}.sql`：仅给 `node` 加列 + DEFAULT + 部分索引 `node_unread_idx`；
  **不进 `node_history`**（派生列策略，同 embedding_4096）。
- `mark_read(node_id, state, at)` 双后端（`pg.py` / `memory.py`）：轻量派生 UPDATE，不 bump `tx_from`、不写历史。
- Web 入口 `POST /browse/api/{id}/read`（`browse.py`）+ CLI `zkc read`（`cli.py`）；检索/详情透出 `reading_state`。

## D2 · R1 详情端点对 archived / 墓碑节点可见性（observation，已处置）

**决策**：墓碑（`deleted_at`）→ 404；`archived`（仅退出调度/默认检索）按 id 直取仍返回并附 archived 标记。

**落地**：`GET /browse/api/{node_id}`（`revisit.py::node_detail_view` + `browse.py` 路由）：
完整 content + track/decay/interval + 版本链摘要；tombstoned→404，archived→返回附标记。`revisit.py` 为纯领域模块（不 import fastapi，守 domain↔web 解耦）。

## D3 · R3 回看候选 cap 与候选源（observation，已处置）

**决策**：cap = 20，纯时间序（static 未读优先 `created_desc` ∪ dynamic 到期），只读投影不改 due/decay 语义；向量近邻纳入属增强、默认关。

**落地**：`revisit.py::revisit_candidates`（只读，消费 `list_due_for_review` 已物化集，**不调 `refresh_decay`**——后者写库）；
`zkc daily` 末尾 revisit 块（`cli.py`）+ `/browse?mode=review-later`（`browse.py`）。

## F-PARITY · node 新列禁入 capture 双实现金标（**guardrail 护栏，closeout promote**）

> 这是本 run 唯一 `kind=guardrail` finding。按 §3.5 双型，护栏常驻、永不进 pool / 永不被 settlement 吸收，
> 退出路径 = **closeout promote 成 durable 决策记录**（即本节）。以下为其 durable 归宿。

**约束**：`pg.py::save()` 的 node fresh-node INSERT 列清单被 Rust `capture_domain.rs` 逐字节镜像，parity 由
`unit-capture` 录制 oracle 锁定。R2 新增 `reading_state` 列**必须**走「仅 DB 加列 + DEFAULT + 轻量 UPDATE 单独维护」，
**不得**进 `save()` 的 INSERT/UPDATE SET 列清单，也不进 `history()` 显式清单（同 embedding_4096）。
违反将致 Rust 侧 capture 金标漂移。

**本次实证（约束满足）**：
- `0012` 只给 `node` 加列 + DEFAULT；`save()` / `node_history` / `history()` 三处列清单**零改动**，capture 前门金标未触碰。
- R2 写面 Rust A-path 镜像（`node_save.rs::run_read` + harness `--mode read`）按 `run_reviewed` 同款落地，
  `reading_state` 非 `dump.sh` 列，写入面经 `--mode read` 的 stdout 投影透出锁定（同 `history_len` 属 stdout-only 可观察量）。
- 证据：`app replay` 基线 250 → **252/252、fallback 0%**，既有金标 git 零 diff（仅新增 `unit-node-light-read-ok` / `-read-studied` 两案）；
  `make test` 712 OK；cargo build 0 警告。

**长期效力**：只要 `node` 表与 capture/recorded-literal 金标仍耦合，本护栏持续约束「向 `node` 加派生列」的一切后续变更
——新列默认走「仅加 DB 列 + DEFAULT + 轻量 UPDATE 单独维护」，不入任何被逐字节镜像的写面列清单。
语义真相常驻 [ta-data-storage.md](../architecture/ta-data-storage.md)（line 54/72）与 ADR-0019 §二；本条为其逐字护栏 + 证据归档。
