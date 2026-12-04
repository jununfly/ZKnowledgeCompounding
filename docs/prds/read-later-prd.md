# ZKnowledgeCompounding · 回看（read-later）PRD

> 状态：v0.2（决策已拍板 2026-12-03，进入实现；详见 §6 决策 + §7 实现方案）。
> 目的：把「好文章先 ingest、之后回看」场景固化为「做什么 / 不做什么 / 怎么算成」，作为后续切片的锚。
> 来源：zj 口述场景（2026-12-03）+ 2026-12-03 代码现状对照（`docs/architecture/ta-data-flow.md` / `ta-data-storage.md` 当前 HEAD）。
> 姊妹篇：多工作台与推荐场景见 `multi-workbench-recommendation-prd.md`；总蓝图见 `knowledge-compounding-prd.md`。

---

## 1. 场景与动机

浏览网页/文档时遇到好文章但没时间细看 → 先 ingest 到 zkc → 之后找时间回看。

**现状对照（2026-12-03，代码已核）**：
- 摄入链路完整可用：MCP `zkc_capture` / Web `POST /capture` → 双轨分流 → node 落库；unrouted 入 `review_queue(classify)` 人工定轨。
- 回看入口只有 `/browse`（结构化 + 4096 向量召回），但 content 仅返回前 80 字 snippet（`web/browse.py:174`），且**无单节点详情端点**。
- **关键缺口**：
  1. **static 轨永不回看**——`decay_score` 对 static 恒 0、不进 due 集合（`decay.py` / ta-data-storage §双轨），而 read-later 的对象（好文章）大概率被分流为 static；
  2. **无阅读状态**——「已存未读 / 读过但未细读」在模型里没有承载位（verdict v2 与 `attention_observation` 均为复审语义，非阅读进度）；
  3. **无回看推荐输出**——`zkc daily` 只写遥测，没有「今天值得重读这 N 篇」视图。

---

## 2. Do What（需求项）

### P0 — 回看最小集（不动调度语义、不动写入闸）

| # | 需求 | 说明 | 验收 |
|---|---|---|---|
| R1 | **单节点详情端点** | `GET /browse/api/{node_id}` 返回完整 `content`、track/decay/interval、版本链摘要（`node_history` 条数与最近 tx 时间）；404 语义对齐墓碑（tombstoned 不可见）。 | curl 可取全文；tombstoned/archived 行为有测试钉住 |
| R2 | **阅读状态位** | node 增加阅读进度字段（`unread → read → studied` 三态，或最小两态 `unread/read`；取值与列名由设计稿定），落 `node` 表 + 轻量派生更新（不写 `node_history`，对齐 §轻量派生语义）；`/browse` payload 与详情端点透出；提供标记接口（Web 人环 + CLI 可选）。 | 状态变更不 bump `tx_from`；memory/pg 双实现等价测试 |
| R3 | **回看候选输出** | `zkc daily` 末尾输出「回看候选」：static 轨按（未读优先，created_at 新→旧）+ dynamic 轨已到期的并集，受每日条数 cap；同时挂 `/browse/api`（如 `mode=review-later`）。**不改 due 集合语义、不改 decay/interval**。 | daily JSON 增 `revisit` 块；候选只读不写 |

---

## 3. 非目标（本文档不做）

- 不改双轨分流、decay/interval 调度语义（R3 是只读投影，不是新的调度轨）。
- 不做自动全文抓取/HTML 解析/图片处理（摄入边界维持「纯文本 title+content」，ADR-0004）。
- 不做跨设备同步、多人协同、权限体系（承总蓝图非目标）。
- MCP 原文读取与推荐输出归姊妹篇 `multi-workbench-recommendation-prd.md`，本文档不含；两 PRD 零硬依赖（见 §4 解耦说明）。

## 4. 约束与依赖

- **写入闸唯一**：阅读状态是 node 派生列的轻量更新，非摄入，走 repository seam（Rust 为默认 owner，Python oracle），对齐 ta-data-storage §Interface；不得绕过唯一写入闸边界。
- **双时态纪律**：阅读状态与 R1 均不得触发版本链写入（派生数据）；node 事实变更仍走完整 `save`。
- **解耦说明（两 PRD 边界）**：本文档与 `multi-workbench-recommendation-prd.md` 是两个独立需求，各自可单独交付——本文档全部读面走 Web `/browse` 与 CLI `daily`，不涉及 MCP tool；姊妹篇的读面走 MCP（`zkc_read`/推荐 tool）。双方共享的只有同一 PG 载体；阅读状态若被姊妹篇 `zkc_read` 读后回执同步，属可选增强而非本文档交付前置。

## 5. 里程碑

**M1**：R1–R3 合入，场景 1 闭环可用（ingest → 日常翻 /browse → daily 回看候选 → 标记已读）。

## 6. 决策（已拍板，2026-12-03）

1. **R2 阅读状态**：三态 `unread → read → studied`；列名 `reading_state`（text + CHECK 约束，默认 `unread`）。标记入口 Web 为主、CLI `zkc read` 可选。`studied`（细读）无自动信号，仅人工标注。
2. **R1 详情端点 archived 可见性**：墓碑（`deleted_at` 非空）→ **404**；archived（非墓碑）→ **仍可直取**并附 `archived` 标记（贴合 ZJ-CONTEXT「归档=小概率按 id 仍可查」，仅退出调度与默认检索）。
3. **R3 回看候选**：每日 cap = **20**；候选源 = static 轨（未读优先，created_at 新→旧）∪ dynamic 轨已到期条目，**纯时间序先行**，4096 向量近邻默认不纳入（属增强，另议）。

## 6.1 遗留待定（非阻塞，可后续切片）

- R3 是否后续纳入 4096 向量近邻作候选源；`studied` 是否接阅读时长自动信号。二者均不阻塞 M1。

---

## 7. 实现方案（细化）

> 本节把 R1–R3 落到文件/接口/数据层，作为切片锚。护栏：node fresh-node INSERT 列清单与
> Rust `capture_domain.rs` 逐字节镜像（parity 由 `unit-capture` 录制 oracle 锁定）——见 §7.4。

### 7.1 R1 单节点详情端点

- **领域层**（`review.py` 同款纯函数，无 HTTP）：新增 `node_detail_view(store, node_id)`：
  - `store.nodes.get(id)` 取完整 node；`id` 不存在或 `deleted_at` 非空 → 抛 `NodeNotFound`（Web→404）。
  - 返回 `{id, title, content(全文), track, decay_score, review_interval_days, interval_source,
    reading_state, archived, created_at, last_reviewed_at, history: {version_count, last_tx_from}}`。
  - 版本链摘要：`store.nodes.history(id)` 长度 + 末元素 `tx_from`（不整包下发历史正文）。
- **Web**（`web/browse.py`）：`GET /browse/api/{node_id}` → `JSONResponse`；404 语义对齐墓碑。SSR 页可后续加详情面板，M1 先给 API。
- **测试**：memory 后端钉住「全文返回 / tombstone→404 / archived 直取带标记 / history 摘要」。

### 7.2 R2 阅读状态位

- **迁移 `0012_node_reading_state`**：`ALTER TABLE public.node ADD COLUMN reading_state text NOT NULL DEFAULT 'unread' CHECK (reading_state IN ('unread','read','studied'))`。**只加 `node`**，不加 `node_history`、不进 INSERT/UPDATE SET 列清单、不进 `history()` 显式清单（同 embedding_4096 派生列策略）。`.down.sql` drop 列。
- **模型** `models.Node`：加 `reading_state: str = "unread"`（`__post_init__` 校验取值域，非法抛 ValueError）。
- **双后端轻量写** `mark_read(node_id, state, at)`：复刻 `mark_reviewed`/`archive` 轻量范式——
  `UPDATE node SET reading_state=%s, version_seq=version_seq+1 WHERE id=%s`（不 bump `tx_from`、不写 `node_history`）；memory 同构置字段 + bump。加进 `NodeRepository` ABC + pg/memory 实现。
  - `pg._row_to_node` 增 `reading_state=d.get("reading_state","unread")`（history 行无该列 → 默认，符合「历史不带阅读态」）。
- **透出**：`browse.search_payload` 每条 hit + `node_detail_view` 带 `reading_state`。
- **标记入口**：Web `POST /browse/api/{node_id}/read`（body `state`）；CLI `zkc read <id> --state read|studied`（可选，走同一 `mark_read`）。
- **测试**：memory/pg 双实现等价；状态变更不 bump `tx_from`、不新增 `node_history` 行（对照 `mark_reviewed` 断言）。
- **Rust A-path 镜像（R2 写面 Rust owner 化）**：`mark_read` 补进 `node_save.rs::run_read`（严格照 `run_reviewed` 轻量范式：单 UPDATE、`version_seq+1`、无 `FOR UPDATE`/无历史/无 `tx_from` bump；**无幂等守卫**，`--times N` 每次都自增）+ 契约 harness `zkc_node_save.py --mode read`（`--state`）。`reading_state` 非 `dump.sh` 列，写入面经 `read` 模式 stdout 投影透出锁定（同 `history_len` 属 stdout-only 可观察量，故未扩 `dump.sh`，既有 `.effects` 零扰动）。2 录制 case（`unit-node-light-read-ok` / `-read-studied`）rust==oracle 逐字节，`app replay` **252/252、fallback 0%**。

### 7.3 R3 回看候选（只读投影）

- **纯函数** `revisit_candidates(store, now=None, cap=20)`（`review.py` 领域层）：
  - static 轨候选 = `search(track="static", order="created_desc")` 中 `reading_state=="unread"` 优先，其余按 created_desc；
  - dynamic 候选 = `list_due_for_review(now)`（复用既有 due，不改语义）；
  - 合并去重、static 在前、截断 `cap`；**全程只读，不写任何状态**。
- **daily**（`cli.py` daily 分支）：`record_daily_observation_auto` 后追加打印/JSON `revisit` 块（复用 `revisit_candidates`）。`meter --json` 不变；daily 输出增 `revisit: {count, items:[{id,title,track,reading_state}]}`。
- **Web**：`/browse/api?mode=review-later&cap=20` → 同候选 payload。
- **测试**：只读性（前后 store 快照不变）、排序（未读优先 + created_desc）、cap 生效、due 集合语义未被改动。

### 7.4 护栏（parity + 双时态纪律）

- **禁触 capture 金标**：R2 新列不进 `save()` 的 node INSERT/UPDATE 列清单，fresh node 经 DB `DEFAULT 'unread'` 取得初始态；Rust `capture_domain.rs` 与 `unit-capture` 录制金标零改动。（R2 的 Rust 镜像只落 `node_save.rs::run_read` 轻量写面，与 capture 版本链金标互不干涉。）
- **双时态纪律**：`reading_state` 是派生列，轻量路径维护；R1 详情端点只读不写。node 事实变更仍走完整 `save()`。
- **写入闸唯一**：所有写经 repository seam（`mark_read`），不在 Web/CLI 层直连 SQL。

### 7.5 切片顺序与验收

1. R1 详情端点（无 schema 依赖，先落，可独立交付）→ `make test` 绿。
2. R2 迁移 0012 + 模型 + 双后端 `mark_read` + 透出 + 标记入口 → 等价 + 不 bump 测试。
3. R3 `revisit_candidates` 纯函数（依赖 R2 的 `reading_state` 做未读优先）+ daily/browse 挂载 → 只读性测试。
4. M1 验收 = R1–R3 合入，场景 1 闭环：ingest → /browse → daily 回看候选 → 标记已读。
