---
doc-kind: architecture-subsystem
authority: primary
authority-id: architecture.subsystem.data-storage
---

## Question

Data Storage 子系统负责什么状态、以什么结构持久化、对上层暴露什么接口、失败时如何自保？本页是这些问题的唯一 durable owner。

本页区分**物理载体**与**访问实现**两层事实：物理载体（PostgreSQL + pgvector 的表结构、迁移、双时态语义）是语言无关的唯一真相；访问实现是对同一载体的读写代码，**现状以 Python 为主、Rust sqlx A-path 正在扩面，目标以 Rust 为默认实现**（见「目标架构」节）。

## Scope

- [implemented] 覆盖 PostgreSQL + pgvector 的物理存储、双时态版本链、双轨字段、decay/interval/embedding/阅读状态字段的落点，以及从 `0001` 到 `0012` 的迁移契约。schema 事实与访问语言无关，两种实现读写同一组表。
- [implemented] 覆盖当前**两套访问实现**：Python `repository` seam（`get_storage()` / `Storage` ABC / `pg.py` raw SQL / `memory.py` fake，现网运行实现 + 录制期 oracle）与 Rust sqlx A-path（`rust/app/src/units/search_sql.rs`、`metrics_report.rs`、`search_embedding.rs`、`node_save.rs`、`orchestrate.rs`，对同一 PG 载体的镜像读写，parity 由 `app replay` 录制 oracle 保证；确定性 SQL 读写面已 225/225 全量收口）。
- [planned] 目标：Rust 为 Data Storage 访问层的**生产默认实现**——代码/证据层已达成（读写面全量 A-path 收口，Python 转 oracle），生产接线（Rust 进程实际承载数据路径）尚未发生，kill switch 与回退按 ADR-0019 §四 保留中；详见「目标架构」。
- [out of scope] 写入这些数据值的**业务时机与调用顺序**归 Data Flow 页；阈值常量取值理由归 §6.5 与 ADR；verdict 终局语义归 ADR-0011/0012；LLM/embedding 的**计算**（非确定性缝）属 provider 层，不在本页。本页只讲「状态长什么样、怎么存、怎么读」。

## Boundaries

- [implemented] **schema 即契约**：物理表结构是两套访问实现的共同真相源；迁移只加列/改约束，不回改历史迁移文件（`migrate.py` sha256 闸门拒绝）。任何访问实现都不得成为结构的第二真相。
- [implemented] **parity 由录制 oracle 保证，而非共享抽象**：Rust 路径不 import Python、不共用 `protocols.py`，而是把 `pg.py` 的 SQL 语义逐条「recorded-literal」复刻，靠 `app replay` 黑盒对照钉死等价。两套实现之间没有运行时耦合，只有回归耦合。
- [implemented] **应用代码依赖注入点**：现状下 Python 侧只依赖 `get_storage()` 返回的 `Storage` ABC，`pg.py` 是 raw SQL + psycopg、**无 ORM**；Rust 侧由前门（`mcp_stdio.rs` / `cli.rs` 的 unit 路由）按 `ZKC_PG_DSN` 是否设置决定走 sqlx 还是回落 Python。
- [implemented] 唯一允许 `docker exec psql` 的路径是 `migrate.py`。`docs/plans/` 等过程态不参与本页任何事实来源；权威链为 code → schema → ADR/架构长期文档。
- [inference] transport（MCP）与 provider（LLM）、encoder 是同级的其他 seam，不属于本子系统，本页只在 Interface 说明它们如何通过访问层取数。

## Responsibility

- [implemented] 持久化九个聚合：`Node`、`Claim`、`ModelingArtifact`、`Edge`、`Context`、`ReviewItem`、`AttentionObservation`、`LLMCallScore`、`TaskSpec/TaskItem`，外加 transform/context/budget 的编排读写。这些是**访问层职责**，语言无关；现状全部由 Python `Storage` 门面提供，Rust 仅覆盖其中一个读子集 + `review_queue.resolve` 一个写点。
- [implemented] 为静态事实提供双时态（valid + transaction time）版本链，为动态条目提供 decay / interval 状态位。
- [implemented] 维护 embedding 双列（`embedding` 768 维 + `embedding_4096` 4096 维）及 HNSW 索引，供相似度检索消费。
- [implemented] 提供注意力预算的唯一外生锚表 `attention_observation`，以及区间调整审计 `interval_adjustment`。

## Owned state

> 本节全部是**物理载体事实**，与访问语言无关；`node` 双时态链、embedding 双列、`node_history` 镜像由 `pg.py` 落地，Rust 路径读取同一批列（`search_sql.rs` 的 `SELECT_COLS` 直取 `node.id/title/content/track/decay_score/created_at`），但**尚未实现写入/版本链**。

- [implemented] **`node` 表**（`0001_baseline_d1_d9.up.sql`）：`id`、`track`（static/dynamic/unrouted）、`routing_confidence`、`valid_from/valid_to`、`tx_from/tx_to`、`decay_score real CHECK[0,1]`、`review_interval`、`last_reviewed_at`、`attention_signal`、`created_at`、`embedding vector(768)`、`archived_at`、`baseline_interval`、`interval_source(auto|human)`。索引含 `node_track_decay_idx` 与 `node_embedding_idx`（HNSW, `vector_cosine_ops`）。**`0012` 加 `reading_state text NOT NULL DEFAULT 'unread' CHECK IN(unread|read|studied)`**（read-later R2）：阅读进度派生列，**只加 `node`、不加 `node_history`**（同 `0008` embedding_4096 派生列策略），另建部分索引 `node_unread_idx`（`WHERE reading_state='unread' AND track='static'`）服务回看候选未读优先排序。
- [implemented] **双轨**：`node.track` 三值枚举（`track_kind`）。静态轨 `decay_score` 恒为 0（`decay.py` 的 `compute_decay_score` 对 `track=="static"` 直接返回 0.0），双时态只服务静态事实演进；动态轨才进入腐化与调度。Rust 侧以 `track::text` 比较/投影，与 psycopg 返回 label 字符串结果集等价（`search_sql.rs:8`）。
- [implemented] **双时态**：`valid_from/valid_to` 是业务时间，`tx_from/tx_to` 是事务时间；`node_history` 镜像 `node` 全列，主键 `(id, tx_from)`，外键 `ON DELETE CASCADE`。版本链采用 append-only 快照：`_locked_snapshot` 对当前行 `FOR UPDATE`，把旧像写入 `node_history`（`tx_to=clock_timestamp()`），再 `UPDATE` 主行并 `tx_from=clock_timestamp()`。`history()` 用显式列清单 `node_history UNION ALL node ORDER BY tx_from`——`0008` 之后禁止 `SELECT *`，因为 `embedding_4096` 不进历史。
- [implemented] **轻量派生更新不写历史**：`update_decay`、`set_embedding_column`、`mark_reviewed`、`archive`、`mark_read`（read-later R2 阅读状态）只改派生状态，不 bump `tx_from`、不写 `node_history`；`tombstone/restore` 作为双时态事实变更走完整 `save` 版本链。
- [implemented] **embedding 双列**：`embedding vector(768)`（nomic，`EMBEDDING_DIM=768`）+ `0008` 新增 `embedding_4096 vector(4096)`（qwen3，`EMBEDDING_4096_DIM=4096`）。白名单 `EMBEDDING_COLUMNS={"embedding","embedding_4096"}` 防注入；相似度用 `<=>`，`sim=1-distance`。`embedding_4096` 明确不入历史（派生数据）。Rust 侧在 `search_sql.rs::run_embedding` / `search_embedding.rs` 复刻同一白名单与 `<=>`。
- [implemented] **其他表**：`meta_claim`（`evidence_refs uuid[] NOT NULL` + `produced_by/revises/tx_from/tx_to` + D9 六字段）、`modeling_artifact`（唯一无 `version_seq`/OCC 的表）、`edge`、`context`/`context_member`、`citation`、`review_queue`、`interval_adjustment`（`kind ∈ baseline|budget|feedback`）、`attention_observation`、`llm_call_score`（`0007`）、`proposal_log`（`0004`+`0006`+`0005`）、`task_queue`（`0009`）、`node_deletion_audit` + `deleted_at`（`0011`）。Rust `search_sql.rs::run_mcp_query` 直读 `meta_claim.evidence_refs`，`run_rqlist`/`run_resolve` 直读直写 `review_queue`。
- [implemented] **OCC / 迁移**：`0003` 加 `version_seq` 列（node / node_history / meta_claim / context）；`schema_migration` 表 + sha256 留痕（`migrate.py`）。迁移执行器目前为 Python-only。
- [implemented] **0001 基线从未被就地修改（F 项取证，2026-12-01）**：三路证据互证——① `git log --follow` 全历史仅一个提交（`e8967b3` 创建），再无触碰；② 提交内文件 sha256 = 当前文件 sha256 = `824880c4…87`；③ 两个独立库的 `schema_migration` 留痕（zkc_dev 应用于 2026-10-30T17:43Z、zkc_metric_record 于 2026-11-27）记录的 sha256 与①②逐字节一致——即**应用时刻写入库的内容与今日文件字节相同**，「应用后被改」被排除（应用前、首次提交前的窗口内文件内容即提交内容，由留痕 sha 封口）。`migrate verify` 双库复跑全 ✓。

## Interface

- [implemented] **注入点（Python）**：`get_storage(kind)` 读 `ZKC_STORAGE`（默认 `pg`；`memory` 走无 DB fake）；`get_dsn()` 读 `ZKC_PG_DSN`，默认 `postgresql://postgres:zkc@localhost:55433/zkc_dev`。
- [implemented] **门面（Python）**：`Storage` ABC 聚合九个仓库属性（`nodes/claims/artifacts/edges/contexts/review_queue/attention/scores/tasks`），并提供 `record_transform` / `load_schedulable` / `load_metric_inputs` / `assemble_context` / `revert_assembly` / `discover_higher_dim` / `purge_node` / `append_deletion_audit` 等编排方法。
- [implemented] **读接口（Python）**：`NodeRepository.search`（结构化：track/q/decay/order）、`search_by_embedding`（向量列可配）、`history`（双时态版本链）、`list_due_for_review`（`decay_score >= SURFACE_THRESHOLD AND (last_reviewed_at+review_interval) <= as_of AND archived_at IS NULL AND deleted_at IS NULL`）。
- [implemented] **写接口（Python，未迁部分现网实现 + 录制期 oracle）**：`save`、`update_decay`、`set_embedding_column`、`set_interval`、`set_baseline_interval`、`audit_interval`、`mark_reviewed`、`archive`、`mark_read`（read-later R2）、`tombstone/restore/hard_delete`、`record_transform`。自 ADR-0019 逐片 cutover（tk0–tk4，2026-12-01）后，上述写面的 Rust 镜像均已收口（见下），Python 侧按 §四 DoD 保留为 oracle 与回退路径。
- [implemented] **阅读状态写接口（read-later R2，2026-12-04）**：`mark_read(node_id, state, at)` 轻量派生 UPDATE（`UPDATE node SET reading_state, version_seq+1`），只落 `node`、不写 `node_history`、不 bump `tx_from`；`memory.py` 提供等价内存实现，pg/memory 双实现等价由 `tests/test_read_later.py::PgReadLaterTest` 锁定。Rust A-path 镜像已收口（`node_save.rs::run_read` + harness `--mode read`，**无幂等守卫**、每次 `version_seq` 自增，区别于 `archive`）：`reading_state` 非 `dump.sh` 列，写入面经 `--mode read` 的 stdout 投影透出锁定（同 `history_len` 属 stdout-only 可观察量），`app replay` **252/252、fallback 0%**。**capture 金标不受染**：新列不入 `save()` 列清单 / `node_history`（护栏 F-PARITY 不变）。
- [implemented] **Rust sqlx A-path（对同一载体的镜像访问）**：入口 `search_sql.rs::run(name, args, dsn)`，`name ∈ {structured, embedding, query, list, due, resolve}`（`resolve` 写路径：injection guard → UUID membership → `UPDATE review_queue SET resolved=true`，其余按 handlers.py recorded-literal）；`node_save.rs`（写面 `save`/`decay`/`interval`/`reviewed`/`read`/`archive`/`embedding`，tk1–tk3；读面 `history`/`bytrack`/`schedulable`/`misc-reads`/`attn-reads`，rA1–rA5）；`orchestrate.rs`（写面 `assembly`/`audit`/`purge`，tk4；读面 `ctx-members`/`ctx-for-node`，rA3）。`metrics_report.rs::load_pg_inputs` 复刻 `pg.py::load_metric_inputs` 的 5 条查询。`search_embedding.rs` 复刻 `search_by_embedding` 的 KNN。**DSN 未设 → `None` → 回落 Python 原实现**；kill switch `RUST_ANYTHING_UNIT_<unit>=original` 强制走 Python。
- [implemented] **检索列选择**：`RETRIEVAL_COLUMN="embedding_4096"`（Web/检索侧默认列）；`search.search(column=)` 可配，编码器失败时降级为仅结构化结果。Web 层处置（ADR-0018 §五 Q2=C + 2026-12-01 E 项评估）：不迁 Rust、维持 Python 现网——`b14d1aa` 后 Web 为纯 FastAPI transport 壳（业务在 `zkc.review`/`zkc.routing`，与 CLI/MCP 同源），`/review` HITL UI 是复审闭环唯一人机界面；`/review/api/observe/auto` 与 CLI `zkc daily` 双入口等价。

## Failure behavior

- [implemented] **并发写（Python）**：`_locked_snapshot` 用 `FOR UPDATE` 行锁 + `version_seq+1` 做乐观并发；`clock_timestamp()` 而非 `now()` 保证提交顺序单调，避免同事务内时间戳相同导致版本链乱序。
- [implemented] **连接模型（Rust，tk0 收口 2026-12-01）**：共享基座 `rust/app/src/db.rs`——`OnceLock` 共享 current-thread tokio runtime + per-DSN `PgPool` 缓存（`max_connections(4)`，进程生命周期内不 `close()`）。替换了早前每函数 `PgPoolOptions::max_connections(1)` 建池即弃的模式；pool 绑定创建它的 runtime，故池共享与 runtime 共享一并收敛，所有 `block_on` 走 `db::block_on`。这也是版本链多语句事务（tk1）的硬前置。
- [implemented] **迁移失败**：`migrate.py` 单事务执行 + sha256 校验；历史迁移文件被改动会触发闸门拒绝，而不是静默漂移。
- [implemented] **无 DB 环境**：`memory.py` 提供同接口的纯内存 fake，供单测在无 PostgreSQL 时跑通；行为以接口等价为目标，不保证 PG 全部语义（如 HNSW、行锁）。Rust 路径无对应 fake，缺 DSN 时回落 Python。
- [implemented] **嵌入列防注入**：`set_embedding_column` / `search_by_embedding`（Python）与 `run_embedding`（Rust `search_sql.rs:127`）均对列名做 `{"embedding","embedding_4096"}` 白名单校验，非法列名直接拒绝。
- [implemented] **`decay_score` 跨语言精度**：`node.decay_score` 是 PG `real`（float32）。SQL 侧直接 `decay_score::float8` 会把 `0.9` 展开为 `0.8999999761581421`，使 `>= 0.9` 这类边界判断与 psycopg 读 `real` 返回 Python float `0.9` 的原实现不一致（曾导致 `decay_controllability` 1.0→0.0、`compounding_factor` 0.75→0.5）。Rust 侧统一经 `numeric` 保留显示精度：`metrics_report.rs:55` 用 `COALESCE(decay_score, 0)::numeric::float8`，`search_sql.rs` 用 `round(COALESCE(decay_score,0)::numeric, N)::float8`。11/11 CLI 黑盒 replay 回归通过。此坑由迁移 case 扩展发现，原过程态证据已随 closeout 删除。
- [inference] 若 `embedding_4096` 回填中断（进程被杀），`embed` 算子设计上幂等可重入，但「中断点的原子性」依赖两阶段写的具体提交边界，代码里有实现意图、`docs/evidence/` 无中断回放证据。

## 目标架构与实施进度（Rust owner 化，ADR-0019）

> 定位：把 Data Storage **访问层**的默认实现从 Python 翻正为 Rust——除「留用收益足够高」的部件外，读写访问一律以 Rust sqlx 为目标 owner，Python `pg.py` 退为未迁部分的现网实现与 oracle。schema（表结构/迁移/双时态语义）不变，改的是 owner 语言，不是数据模型。逐片 cutover 由 dp-driven 载体跟踪（2026-12-01 全部收口，逐字纪要见 `docs/evidence/data-storage-rust-decisions-2026-12-01.md`）。

- [implemented] **写路径收敛到 Rust（tk0–tk4，2026-12-01）**：共享连接基座（tk0 `db.rs`）→ `save`+`_locked_snapshot` 版本链多语句事务（tk1 `node_save.rs`）→ 严格 OCC `decay`/`interval`（tk2，含 psycopg 同事务可见性与 `::text` 精度对齐）→ 轻量派生 `reviewed`/`archive`（幂等守卫）/`embedding`（列白名单，tk3）/`read`（read-later R2 `mark_read`，无幂等守卫，每次自增 `version_seq`）→ 编排写 `assembly`/`audit`/`purge`（tk4 `orchestrate.rs`，FK CASCADE 级联语义锁定）。不变式等价：「轻量派生更新不写历史 / 事实变更走完整版本链」由 stdout `history_len` 投影 + effects 联合锁定（`read` 的 `reading_state` 非 `dump.sh` 列，经 `--mode read` 投影透出锁定）。`app replay` 199→216/216；read-later R2 镜像补 2 案 → **252/252、fallback 0%**。
- [implemented] **读路径收敛到 Rust（rA1–rA5，2026-12-01）**：`search_sql.rs`/`metrics_report.rs` 既有读 A-path 之外，`history` 双时态版本链读、`list_by_track`、`load_schedulable` 复合读（rA1/rA2）、`contexts.list_members`/`list_for_node`（rA3，compose-assemble 契约）、`count_nodes_created_since`/`list_tombstones_before`/`citation_counts`/`node_citation_count`/`last_purge_at`/`discover_higher_dim`（rA4 复合契约）、attention/score 读面 `get`/`list_recent`/`count_proposals`/`dismissed_seed_ids`/`llm_call_score.list_recent`（rA5，含 seed 决定论修复：`llm_call_score`/`attention_observation` 补进 TRUNCATE 名单）已逐点 `app replay` 收口（dp-driven 载体 data-storage-rust-read，replay 216→**225/225、fallback 0%**）；Python 读实现就此转 oracle。对齐口径：无 ORDER BY 的读两侧统一排序投影、real 精度 `::text` 往返、`EXTRACT` numeric→`::float8`、int4 列按 i32 解码。
- [implemented] **迁移执行器评估（tk5，2026-12-01）**：`migrate.py` 的 sha256 闸门 + 单事务 runner **维持 Python owner**——触发 ADR-0019 §五「留用非 Rust 收益足够高」例外：离线工具非热路径（Rust 化双运行时收益为零）、R19 自研决策有 test_r19_guard 守卫、且它是「唯一允许 docker exec psql」的 [implemented] 边界路径（sqlx 直连会打破该不变量并失去 `--single-transaction` 语义）。此判定可被后续新 ADR 翻案。
- [implemented] **连接模型（tk0，2026-12-01）**：共享 `PgPool`（`db.rs`，对应 `connection.py` 的角色）已落地，见 Failure behavior 节。

**留用非 Rust 的判据（benefit-gated）**：仅当翻 Rust 的代价显著高于收益、且**不构成生产双运行时成本**时保留 Python。据此：

- [implemented] `memory.py` 无 DB 单测 fake（tk6，2026-12-01，Human 拍板 (a)）：`MemoryStorage` 保留为 **Python 单测替身**，不提供 Rust 侧 fake——Rust 可证性口径是「契约 harness + 真 PG 录制 case」，fake 对 Rust 测试无职责；接口等价漂移风险限定在 Python 单测替身内部，不跨运行时。
- [inference] **不在本页 Rust-first 范围**：search/ingest/routing 的 **domain 逻辑**（非 SQL 访问）因 LLM/embedding 非确定性缝须先有「可固化录制缝」方案才可迁 Rust——该方案已由 [ADR-0021](../zj-adr/0021-domain-recording-seam-design.md) 确立（canned provider + provider 出参化）。切片进度：**sA1（search 双路 merge）、sA2（routing 双信号 merge）、sA3（ingest_with_routing 全链）三片均已各自 `app replay` 收口**（`unit-search-domain` / `unit-routing-domain` 纯函数 A-path，`unit-ingest-domain` 含 fresh-node INSERT + classify 入队写副作用 A-path）——**胶合层 Destination 已经 [ADR-0022](../zj-adr/0022-domain-glue-rust-destination.md)（accepted，2026-12-02）正式转 Rust 为语义真相源，Python 退现网实现 + 录制 oracle；生产接线待 0022 §四 sB1–sB3 逐片门**——属 Data Flow / provider 层（provider 本体不迁，0022 §决策摘要 2），不阻塞本页 SQL 访问层的 Rust 化。

> ℹ️ **权威依据（已由 ADR-0019 确立）**：本「目标架构」把 Rust 定为**写面默认 owner**，超出 ADR-0018（2026-11-29 已接受）「Rust 前门 + Python domain 委托，双运行为既定成本」的现行终态。该 Destination 重定义已由 [ADR-0019](../zj-adr/0019-data-storage-rust-write-owner.md)（accepted，2026-12-01）确立——**仅就确定性 SQL 访问写面**局部收窄 0018；ADR-0018 其余口径不变。确定性 SQL 写面已按 §四 DoD 逐片收口（tk0–tk4，app-replay 216/216 / fallback 0%）；读路径收敛已同日收口（rA1–rA5，app-replay 225/225 / fallback 0%）。

## Source map

- `../../src/zkc/repository/__init__.py` — 注入点 get_storage
- `../../src/zkc/repository/protocols.py` — Storage ABC 与九个仓库协议
- `../../src/zkc/repository/models.py` — Node/Claim/Track 等 dataclass
- `../../src/zkc/repository/connection.py` — DSN 与连接
- `../../src/zkc/repository/pg.py` — PgStorage / PgNodeRepository 全部 raw SQL
- `../../src/zkc/repository/memory.py` — 内存 fake
- `../../src/zkc/migrate.py` — 迁移器与 sha256 闸门
- `../../src/zkc/tuning.py` — SURFACE/ROT/EMBEDDING_DIM 阈值唯一真相源
- `../../src/zkc/decay.py` — 静态轨 decay 恒 0 与 compute_decay_score
- `../../src/zkc/embedding_backfill.py` — 4096 列回填算子
- `../../rust/app/src/units/search_sql.rs` — Rust sqlx A-path：structured/embedding/query/rqlist/due + `review_queue.resolve` 写
- `../../rust/app/src/units/metrics_report.rs` — Rust sqlx `load_metric_inputs` 复刻 + decay `::numeric` 精度
- `../../rust/app/src/units/search_embedding.rs` — Rust KNN 复刻
- `../../rust/app/src/units/node_save.rs` — Rust 版本链写 A-path（tk1）：`FOR UPDATE`+`node_history`+OCC `version_seq`；OCC 冲突路径（tk2）：`decay`（轻量，不入历史）/`interval`（事实，冲突回滚快照）严格 OCC；轻量派生（tk3）：`reviewed`/`archive`（幂等守卫）/`embedding`（列白名单）/`read`（read-later R2 `mark_read`，`reading_state` 入投影透出）
- `../../scripts/zkc_node_save.py` — node 写面（save/decay/interval/reviewed/read/archive/embedding）的 process-only 契约 harness（录制 oracle）
- `../../rust/app/src/units/orchestrate.rs` — Rust 编排写 A-path（tk4）：`assembly`（assemble+revert 级联语义）/`audit`（无 FK 审计行）/`purge`（hard_delete CASCADE）
- `../../rust/app/src/mcp_stdio.rs` — Rust 前门，DSN/kill-switch 路由
- `../../migrations/0001_baseline_d1_d9.up.sql`
- `../../migrations/0002_node_history.up.sql`
- `../../migrations/0008_node_embedding_4096.up.sql`
- `../../migrations/0011_node_tombstone.up.sql`
- `../../migrations/0012_node_reading_state.up.sql` — read-later R2 `reading_state` 派生列 + 部分索引 `node_unread_idx`
- `../../src/zkc/revisit.py` — read-later 纯领域层（`node_detail_view`/`mark_read`/`revisit_candidates`，无 fastapi 依赖）
- `../../src/zkc/web/browse.py` — R1 `GET /browse/api/{id}`、R2 `POST /browse/api/{id}/read`、R3 `?mode=review-later`

## Related authority

- [Data Flow](ta-data-flow.md) — 本子系统状态的写入时机与读取链路；其 `[planned]` 最小 UoW seam（2026-12-01 G 项评估后由「Application Service 层」收窄）与本节 Rust owner 化是两条独立演进线。
- [ADR-0018 Rust 迁移 Destination 重定义](../zj-adr/0018-rust-migration-destination-redefined.md)（accepted）— 现行终态为「Rust 前门 + Python domain 委托」。
- [ADR-0019 Data Storage 写面默认 owner 转 Rust](../zj-adr/0019-data-storage-rust-write-owner.md)（accepted）— 本「目标架构」节的 Destination 依据；局部取代 0018 中确定性 SQL 写面归属，逐片 cutover 受其 §四 DoD 门约束。
- [架构本体·数据模型（原 §5）](../evidence/architecture-v1.2-source-2026-11-19.md) / [架构本体·调度与预算（原 §6.5 interval 三层）](../evidence/architecture-v1.2-source-2026-11-19.md) — 设计论证与阈值校准来源；本页只记实现态，不复制论证。
- [ADR-0011 verdict 语义 v2](../zj-adr/0011-verdict-semantics-v2.md)（accepted）与 [ADR-0013 墓碑软删](../zj-adr/0013-node-tombstone-soft-delete.md)（accepted）— 解释 `archive`/`deleted_at` 的语义 decidability；ADR-0012 为 spec-frozen，仅作规格参考。
- [BOUNDARIES.md](../BOUNDARIES.md) — docs/code/roadmap 解耦约定。
