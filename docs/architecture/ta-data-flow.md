---
doc-kind: architecture-flow
authority: primary
authority-id: architecture.flow.data-flow
---

## Question

一条知识从被摄入到可被检索，经过哪些环节、每个环节改变什么状态、失败时如何退出？本页是这条主链路及其旁路的唯一 durable owner。

## Scope

- [implemented] 覆盖两条摄入入口（MCP `zkc_capture`、Web `capture_note`）共用的摄入→分流→落库→衰减→到期决策→复利变换→检索主链路；CLI 无 `capture` 子命令，只提供 `daily/decide/meter/p64/archive/tombstone/embed` 控制面。
- [implemented] 覆盖旁路：interval 三层调度（L1/L2/L3）、复审终局分支（verdict v2）、墓碑软删→TTL 真删、embedding 双列补齐、语料批量归档、更高维 context 提议、claim 忠实度闸门。
- [inference] 本页 `[implemented]` 表示代码能力存在；「是否进入生产调用链」在各条显式注明。代码有实现但生产未接线的分支（真蒸馏、忠实度自动闸门、L2 oversubscribe）不得读作运行时保证。
- [planned] 目标架构（**2026-12-01 G 项评估后收窄**）：原「Application Service 大层」中「统一对外读写接口」的动机已被既有事实吸收——唯一写入闸 `ingest_with_routing` + MCP handlers + CLI direct-mode 纯函数（ADR-0007）共同承担了 adapters 收敛，adapters 不再需要中间门面。**保留的唯一欠账是事务边界（最小 UoW seam）**：`pg.py` 32 处方法级 `commit()`，多步域流程（`ingest_with_routing` 落库+入队、`apply_distill` scores→claims、interval 三连写）非原子。收口形态：`Storage.transaction()` 挂起方法级提交的上下文管理器，主链逐条收拢为单事务；该欠账独立于 Rust 迁移，可单独实施。原列「`cli.py` 复用 `web.review`」偏差已由 b14d1aa 解耦（`zkc.review`）关闭；「三入口各自 `get_storage()`」重定性为注入点常态而非偏差。`[planned]` 不表示已实现。
- [out of scope] 各状态位的物理结构归 Data Storage 页；阈值取值理由归[架构本体·调度与预算（原 §6.5）](../evidence/architecture-v1.2-source-2026-11-19.md) 与 ADR；一次性取证读数归 `docs/evidence/`（不作 proof）。本页只讲「状态如何随时间迁移、谁触发谁」。

## Boundaries

- [implemented] 主链路的唯一写入闸是 `ingest_with_routing`：MCP `capture_documents` / Web `capture_note` 都必须过它分流，绕过它直接写 node 是禁止的。`CaptureProfile` 白名单只含 `node`、黑名单五个危险写；闸机附带的写只有 unrouted 入 `review_queue(classify)`。旧 `ingest_node()` 仍公开直写，但 `src/zkc` 内无调用点。**Rust parity 镜像**：ADR-0021 sA3 已把本闸（merge + fresh-node INSERT + classify 入队）复刻为 `unit-ingest-domain` A-path 并 `app replay` 收口——**胶合层 Destination 已经 [ADR-0022](../zj-adr/0022-domain-glue-rust-destination.md)（accepted，2026-12-02）正式转 Rust 为语义真相源**；生产现网写入路径仍是 `ingest.py`（Rust unit 为真相源 + parity 镜像），`zkc_capture` success path 已由 [ADR-0022](../zj-adr/0022-domain-glue-rust-destination.md) §四 sB2 接线（2026-12-02，`mcp_stdio` capture 臂走 Rust `capture_domain::run_capture`；Web ingest 入口仍 Python，至 sB3/Open-2）。
- [implemented] **入口差异**：MCP 在闸后调 `initialize_decay` + `update_decay`；Web `capture_note` 不做 decay 初始化（新节点 `decay_score` 保持模型默认 0.0，由后续 `refresh_decay` 计算）。
- [implemented] transport（`src/zkc/transport/`）是零领域语义的 JSON-RPC 2.0 协议层，只做帧编解码与分发；领域逻辑在 `mcp/handlers.py`。契约 `contract_v1.json` 白名单五个 tool + blacklist；**防换名由 `contract.py::is_blacklisted` 的词形匹配实现**，不是 JSON 字符串比对本身。
- [implemented] LLM 调用全部走原生 Ollama API（`/api/chat` + `format:json`；`/api/embed`），不经 `/v1`、`response_format`、Instructor/LangGraph。
- [inference] 旁路 A（interval）与终局分支（verdict v2）共享 `node.review_interval` 字段但语义不同：前者是调度参数，后者在 changed/stale-cover 时会把该字段**重置回 L1 基线**。这是两套机制的耦合点，也是易错点。
- [inference] 墓碑/恢复/真删是**显式人环动作**：`operator` 必填即 zj 本人授权；自动月扫只处理已满 TTL 的既有墓碑，绝不代理 mark/restore。
- [planned] **最小 UoW seam（未实现，原「统一应用服务层」评估后收窄，见 Scope）**：外部入口（`capture` / `query` / `decide` / `tombstone mark|restore` / `sweep` / `embed` / `archive --corpus` / `daily` / `meter` / `p64`）的对外契约统一已由「唯一写入闸 + handlers + CLI 纯函数」达成，不再另立 `ZkcApplicationService` 门面。剩余目标：`Storage.transaction()` UoW——内部拥有事务边界与原子回滚（OCC/锁、幂等键、审计写入随主链逐步收拢），替换 `pg.py` 的方法级 32 处 `commit()` 使多步域流程原子。当前 `get_storage()` 统一存储获取、不承担 UoW；原登记的 `cli.py` 复用 `web.review` 偏差已由 b14d1aa 解耦关闭（现 `from zkc.review import …`，无 fastapi 依赖），三入口 `get_storage()` 为注入点常态。

## Trigger

- [implemented] **摄入**：MCP `zkc_capture` 收到文档、Web `capture_note` 收到笔记；两者都过 `ingest_with_routing`。CLI 无摄入子命令。
- [implemented] **衰减到期**：`review_queue_view` / `process_expired_view` 先 `refresh_decay` 再 `list_due_for_review`，命中 `decay_score >= SURFACE_THRESHOLD(0.6)` 且 `last_reviewed_at + review_interval <= as_of` 的动态节点。`zkc daily` 只写当日遥测（`pushed`/`queue_remaining`）并在末尾挂月扫，**不执行 expiry 分流**。
- [implemented] **人工复审**：`zkc decide --id --verdict`（或 Web 复审端点）对 due 条目做终局裁决；verdict 与内容载荷必须由 zj 本人逐条给。
- [implemented] **检索**：MCP `zkc_query` / `/browse` 收到查询串。
- [implemented] **删除链路**：CLI `zkc tombstone mark/restore --operator` 或 Web `/review/api/tombstone/mark|restore`（人环）；CLI `zkc tombstone sweep` 或 `zkc daily` 末尾挂载月扫（自动、月度门闩）。
- [implemented] **显式旁路**：`zkc embed`（补向量）、`zkc archive --corpus`（批量归档）、复审页更高维提议/人审、claim 忠实度人审队列。

## C4图

以下三图是正文的 C4 投影：前两图为现状（Context / Component as-is），第三图为目标架构（Component planned）。现状图不新增事实，细节以 Boundaries / Sequence / Failure or exit behavior 为准；目标图中的 Application Service 尚未实现，仅用于对齐方案，不得读作运行时保证。有向边表示触发或数据流，不等同于函数调用栈。

```mermaid
C4Context
    title ZKnowledgeCompounding · 知识数据流 · 系统上下文

    Person(zj, "zj", "Human 授权源：verdict / content / operator")
    System_Ext(mcp_client, "MCP 客户端", "zkc_capture / zkc_query")
    System_Ext(web_ui, "Web 页面", "capture_note / browse / review / tombstone")
    System_Ext(cli, "zkc CLI", "控制面：daily / decide / meter / p64 / archive / tombstone / embed")

    System_Boundary(zkc, "ZKnowledgeCompounding") {
        System(app, "知识复利服务", "摄入到检索的主链路与旁路")
    }

    System_Ext(ollama, "Ollama", "原生 /api/chat + /api/embed")
    System_Ext(pg, "PostgreSQL + pgvector", "双时态版本链 / 向量双列 / 审计表")

    Rel(zj, web_ui, "复审 / 内容载荷 / 墓碑授权")
    Rel(zj, cli, "decide / tombstone --operator / sweep")
    Rel(mcp_client, app, "文档摄入 / 查询")
    Rel(web_ui, app, "笔记摄入 / 浏览 / 复审")
    Rel(cli, app, "控制面命令")
    Rel(app, ollama, "chat_json / embed / distill LLM")
    Rel(app, pg, "save / due / archive / purge")
```

组件视图把主链路六步与三条旁路放在同一张图里；`distill` 与 `faithfulness` 的「生产未接线」约束不因出现在图中而改变。

```mermaid
C4Component
    title ZKnowledgeCompounding · 知识数据流 · 当前组件视图（as-is）

    Person(zj, "zj", "Human 授权源")
    System_Boundary(zkc, "ZKnowledgeCompounding") {
        Container(mcp, "MCP 适配层", "Python", "transport / handlers / capture")
        Container(web, "Web 适配层", "Python", "capture_note / browse / review")
        Container(cli, "CLI 控制面", "Python", "daily / decide / meter / p64 / archive / tombstone / embed")

        Container_Boundary(core, "领域核心与旁路") {
            Component(ingest, "ingest_with_routing", "写入闸", "唯一摄入闸")
            Component(routing, "route_text", "双轨分流", "DecisionRouter + LexicalRouter")
            Component(decay, "decay / expiry", "到期决策", "refresh_decay / route_expired")
            Component(distill, "distill / cross_source", "复利变换", "claim / artifact / context")
            Component(search, "search", "检索输出", "结构化 + 向量双路")
            Component(sched, "scheduling", "旁路 A", "L1 / L2 / L3 + 标注率闸门")
            Component(verdict, "decide_review", "终局分支", "verdict v2 五 reason")
            Component(delete, "tombstone / sweep / purge", "旁路 B", "软删 → TTL → 真删")
            Component(bypass, "embed / corpus / context / faithfulness", "旁路 C", "显式触发或人审")
        }

        ContainerDb(store, "Repository seam", "Python", "memory / pg 实现")
    }

    System_Ext(ollama, "Ollama", "原生 /api/chat + /api/embed")
    System_Ext(pg, "PostgreSQL + pgvector", "durable store")

    Rel(zj, web, "verdict / content / operator")
    Rel(zj, cli, "decide / tombstone / sweep")

    Rel(mcp, ingest, "capture_documents")
    Rel(web, ingest, "capture_note")
    Rel(ingest, routing, "route_text")
    Rel(routing, store, "save / classify 入队")
    Rel(routing, ollama, "chat_json")
    Rel(decay, store, "refresh_decay / list_due_for_review")
    Rel(decay, store, "route_expired 入队或归档")
    Rel(cli, verdict, "decide --verdict")
    Rel(web, verdict, "复审端点")
    Rel(verdict, store, "版本重置 / 归档 / 标注")
    Rel(distill, ollama, "真蒸馏 LLM")
    Rel(distill, store, "claim / artifact / context")
    Rel(search, ollama, "embed")
    Rel(search, store, "结构化筛选 / 向量候选")
    Rel(mcp, search, "zkc_query 脱敏")
    Rel(web, search, "browse 不脱敏")
    Rel(sched, store, "baseline / budget / AIMD 审计")
    Rel(cli, delete, "tombstone mark / restore / sweep")
    Rel(web, delete, "墓碑人环端点")
    Rel(delete, store, "审计 + 真删")
    Rel(cli, bypass, "embed / archive --corpus")
    Rel(web, bypass, "更高维 / claim 人审")
    Rel(store, pg, "repository seam")
```

**目标组件视图（planned）**：adapters 不再直接取存储或互相 import 业务函数，统一经过 Application Service；一致性由该层内部的 UoW / OCC / 幂等机制保证，不是由「多一层」本身保证。

```mermaid
C4Component
    title ZKnowledgeCompounding · 知识数据流 · 目标组件视图（planned）

    Person(zj, "zj", "Human 授权源")
    System_Boundary(zkc, "ZKnowledgeCompounding") {
        Container(mcp, "MCP 适配层", "Python", "transport / handlers / capture")
        Container(web, "Web 适配层", "Python", "capture_note / browse / review")
        Container(cli, "CLI 控制面", "Python", "daily / decide / meter / p64 / archive / tombstone / embed")

        Container(app_service, "Application Service", "Python · planned", "统一读写接口 / UoW / OCC / 幂等 / 审计")

        Container_Boundary(core, "领域核心与旁路") {
            Component(ingest, "ingest_with_routing", "写入闸", "唯一摄入闸")
            Component(routing, "route_text", "双轨分流", "DecisionRouter + LexicalRouter")
            Component(decay, "decay / expiry", "到期决策", "refresh_decay / route_expired")
            Component(distill, "distill / cross_source", "复利变换", "claim / artifact / context")
            Component(search, "search", "检索输出", "结构化 + 向量双路")
            Component(sched, "scheduling", "旁路 A", "L1 / L2 / L3 + 标注率闸门")
            Component(verdict, "decide_review", "终局分支", "verdict v2 五 reason")
            Component(delete, "tombstone / sweep / purge", "旁路 B", "软删 → TTL → 真删")
            Component(bypass, "embed / corpus / context / faithfulness", "旁路 C", "显式触发或人审")
        }

        ContainerDb(store, "Repository seam", "Python", "memory / pg 实现")
    }

    System_Ext(ollama, "Ollama", "原生 /api/chat + /api/embed")
    System_Ext(pg, "PostgreSQL + pgvector", "durable store")

    Rel(zj, web, "verdict / content / operator")
    Rel(zj, cli, "decide / tombstone / sweep")

    Rel(mcp, app_service, "capture / query")
    Rel(web, app_service, "capture / browse / review / tombstone")
    Rel(cli, app_service, "控制面命令")

    Rel(app_service, ingest, "统一写入闸")
    Rel(app_service, routing, "route_text")
    Rel(app_service, decay, "refresh / due / route_expired")
    Rel(app_service, verdict, "decide --verdict")
    Rel(app_service, distill, "真蒸馏 / 结合 / 装配")
    Rel(app_service, search, "zkc_query / browse")
    Rel(app_service, sched, "baseline / budget / AIMD")
    Rel(app_service, delete, "tombstone / sweep / purge")
    Rel(app_service, bypass, "embed / archive / 更高维 / claim 人审")
    Rel(app_service, store, "UoW 单一读写口")

    Rel(routing, ollama, "chat_json")
    Rel(distill, ollama, "真蒸馏 LLM")
    Rel(search, ollama, "embed")
    Rel(store, pg, "repository seam")
```

**落地验收约束（planned）**：并发 `decide` 必须由 OCC/锁给出确定结果（成功或明确拒绝/重试），不得静默覆盖；版本写入、审计与入队在同一 UoW 边界内（PG 事务 / memory 等价串行化）；幂等键覆盖 tombstone/purge 告警与日观测；三入口移除对 `get_storage()` 与 `web.review` 的直接依赖。该层尚无源文件，故不列入 Source map；落地后再同步。

## Sequence

**主链路（6 步）：**

1. [implemented] **摄入**：MCP `capture_documents` / Web `capture_note` → `ingest_with_routing`（`ingest.py`）。MCP 闸后另调 `initialize_decay` + `store.nodes.update_decay`；Web 无此步。
2. [implemented] **双轨分流**：`routing.route_text` → `DecisionRouter.predict`（信号 A：`OllamaClient.chat_json` → `/api/chat`，`format:json` + `temperature=0`）+ `LexicalRouter.predict`（信号 B：TF-IDF，embedding-free，语料 `data/lexical_corpus.json`）。双信号一致才提交真实轨道（`dual-agree`）；不一致/低置信走 `abstain-disagree`/`abstain-llm`。**离线兜底只在 `health()`（`/api/tags`）探活失败或调用方声明 `llm_available=False` 时触发**（`lexical-only`，否则 `abstain-offline`）；`chat_json` 返回 None 属弃权而非离线兜底。产出 `track ∈ {static, dynamic, unrouted}`；词法 gate 可由语料推导（`corpus-derived`，**不写回 tuning 的 CALIBRATED**）。
3. [implemented] **落库**：`store.nodes.save` 写双时态版本链 + OCC 版本快照；`unrouted` 入队 `review_queue(action='classify')`。人工定轨 `resolve_classify` 落轨并 resolve 队列；只有显式传 `lexical_router` + `lexical_corpus_path` 才回灌词法语料并 refit——**生产 `classify_resolve_action` 未传这两个参数，实际不回灌**。
4. [implemented] **衰减到期决策**：仅动态轨。`process_expired_dynamic_nodes` → `refresh_decay` → `list_due_for_review` → `expiry.route_expired`：三类终局 `captured→ARCHIVE`（立即归档，单程票）、`contextual→DISTILL`、`orphan→ABSTAIN`；`attention_pressure ≥ PRESSURE_DEFER(0.8)` 时 contextual 也改判 ABSTAIN。`decay < ROT_THRESHOLD(0.9)` 不可路由。**生产入口未传 `distiller`**：DISTILL 只入 `review_queue` 等人审；只有显式注入 distiller 才跑 `apply_distill` 落 claim。
5. [implemented] **复利变换**：`distill.distill_node` → `_build_prompt` + `DISTILL_SCHEMA_HINT` → `llm.make_distill_llm`（间接调 `ollama_chat`：`/api/chat` + `format:json` + `think:false` + `num_ctx=8192` + `num_predict=1024`）→ `validate_result`（每条 claim ≥1 引用，算子内与应用层各一次）→ `apply_distill`：`store.scores.record(LLMCallScore)` **先于** `store.claims.save` → `mark_reviewed` → 进入 captured 28d 观察期（下次到期由 ARCHIVE 收口）。结合算子 `cross_source.apply_combine` 产物走 `ArtifactRepository.save`，装配走 `store.assemble_context`。**生产到期流默认不注入 distiller，真蒸馏只由显式接线/脚本驱动**。
6. [implemented] **检索输出**：`search.search` → 结构化筛选（`store.nodes.search`）+ 向量候选（注入 encoder 时 `encoder([q])` → `/api/embed` → `search_by_embedding`）。`search` 默认 `column="embedding"`（768d）；**只有 `/browse` 覆盖为 `embedding_4096` + `make_encoder_4096`**。脱敏发生在 MCP `zkc_query` handler（不返 content/statement）；`/browse` 返回 80 字 content 摘录与完整 claim statement，属内部浏览面。

**旁路 A — interval 三层（全部在 `scheduling.py`）：**

- [implemented] L1 基线：`baseline_for_signals`（经 `baseline_for_node`）→ `assign_baselines` 写 `baseline_interval` 与 `review_interval` 同值（`set_baseline_interval`），并写 `audit_interval(kind='baseline')`；首次赋基线时同步 `mark_reviewed`，否则 `last_reviewed_at=NULL` 会让节点永远排不进 due。`interval_source='human'` 跳过。
- [implemented] L2 预算归一：`fit_budget_rows` → `fit_budget`，有 degraded 行才落库，顺序为 `record_transform('budget_fit')` → `set_interval` → `audit_interval(kind='budget')`（transform id 作为 `produced_by`）。预算估计由 `update_budget_from` 内部调 `estimate_budget_from`（删失感知 p25），再 EMA + 单调护栏；**oversubscribe×1.5 在独立的 `l2_target`，不在 `update_budget_from`，且 `l2_target` 当前无生产调用者**。
- [implemented] L3 AIMD：`classify_review` + `adapt_interval_math`（`AIMD_UP=1.5` / `AIMD_DOWN=0.7`）→ `adapt_interval` + `set_interval`；仅 `applied=True` 才写 `audit_interval(kind='feedback')`。触底条件为 `verdict=='too_late'` 且已到下界仍无法收缩（`floor_hit`）→ `archive` + `audit_interval(kind='floor_hit_archive')`。标注率闸门 `rate<70%` 停机（样本 `<10` 时 `rate=None`、**gate=open 放行**，不冻死 warm-up）；`MIN_INTERVAL_DAYS=0.25`。`interval_source='human'` 豁免自动改写，但 verdict v2 的 `_reset_to_l1_baseline` 会以 `'auto'` 覆盖标记（人工终局动作，非自动改写）。
- [implemented] **verdict v2 后**：`decide_review` 不再调用 `adapt_interval`（外生锚归零；旧 `OUTCOME_VERDICT` 映射已删，`adapt_interval` 现仅由测试/仪表路径驱动）。

**终局分支 — verdict v2（`src/zkc/review.py` 的 `decide_review`；`web/review.py` 为 HTTP 适配层，re-export 保留 back-compat）：**

- [implemented] 五值互异 reason：`still_valid / changed / stale_overwrite / stale_purged / browsed_without_label`。
- [implemented] `browse` → `mark_reviewed`，留回路；`still_valid` → `mark_reviewed`，interval 不变，留回路。
- [implemented] `changed`（content 必填）→ `_write_content_version`（写双时态新版本，不触发 distill）+ `_reset_to_l1_baseline`（interval 重置回基线）+ `mark_reviewed`，**留回路**。
- [implemented] `stale/cover`（branch+content 必填）→ 同 changed（reason=`stale_overwrite`）；`stale/purge`（branch 必填）→ `store.nodes.archive`，**退出回路**（reason=`stale_purged`）。
- [implemented] 末尾统一累加今日 `AttentionObservation`（`completed++`；非 browse 才 `labeled_completed++`）。
- [implemented] 决策入口参数是 `outcome`（CLI `--verdict`）；`ValueError` 在 HTTP 层映射为 400。看板/仪表只读 `gate`，**不再用复审标注改写 interval**。

**旁路 B — 墓碑软删 → TTL 真删（ADR-0013 落地，2026-11-16）：**

- [implemented] `mark_tombstone` / `restore_node`（`tombstone.py`）：`operator` 必填即 zj 本人授权，CLI `zkc tombstone mark/restore --operator` 或 Web `/review/api/tombstone/mark|restore` 触发；`store.nodes.tombstone/restore` 属双时态事实变更走完整 `save` 版本链，写 `node_deletion_audit`；**不改 interval、不写标注埋点、不触发 distill**。幂等：已墓碑/未墓碑 no-op。
- [implemented] 时区不变量：墓碑时刻与月扫 cutoff 必须 aware UTC。naive 本地时区（UTC+8）会把墓碑时刻未来化 8h，导致永远扫不到——这是 11-16 时区 bug 修复的语义。
- [implemented] `sweep_tombstones`（`sweep.py`）：由 `zkc tombstone sweep` 或 `zkc daily` 末尾非侵入挂载触发；月度门闩（同月已扫则 no-op）、TTL=7d 起算（实际真删落在 7~37d）、`dry-run` 零写入；失败吞异常不阻塞 daily 真值收口；不注册系统级调度，只处理既有墓碑。
- [implemented] `purge_node` → `purge_gate.gate_and_report` → `store.purge_node` + 独立 `node_deletion_audit(purge)`：TTL 未满或非墓碑拒删；三处引用（`meta_claim.evidence_refs` / `modeling_artifact.evidence_refs` / `citation.citing_node_id`）任一命中即拒删并写 `task_queue` 告警 `tombstone_purge_blocked`（按 day+kind 幂等）交 zj 人工裁决；无引用才 CASCADE 真删。`attention_observation` 不随节点回退。

**旁路 C — 其他显式触发的旁路：**

- [implemented] **embedding 双列补齐**：`zkc embed` → `embedding_backfill.backfill_embeddings`，全轨幂等、空正文用标题兜底，**不在 capture 链路自动触发**；列结构归 Data Storage 页。
- [implemented] **语料批量归档**：`zkc archive --corpus` → `corpus.archive_corpus`，只写 `archived_at`、移出调度回路，不写标注埋点；与 `captured→ARCHIVE`、`floor_hit`、`stale-purge` 并列为退出 due 集合的触发者。
- [implemented] **更高维 context 提议**：复审页以当日 due 节点为种子 → `ContextAssembler.propose_higher_dim_daily`（相似度/近邻数/同种子去重三闸门 + 每日 cap）**只提议不落库**；`approve_higher_dim` 人审确认才 `create_higher_dim` 落 context/transform，`dismiss_higher_dim` 当日跳过；阈值未校准须显式标 `calibrated=False`。
- [implemented] **claim 忠实度闸门**：`faithfulness.gate_new_claims` 产 `auto_passed/pending_human/human_confirmed/human_rejected/sampled_pending` 五状态与六路由；judge 不可用（本机 4B/9B 被否）→ 全 `pending_human`，绝不静默 auto-pass；人审 `confirm/reject/edit` 经 `adjudicate_claim` 落 `human_verdict_at`，终态不可二次裁决；R11 独立预算，不写 `attention_observation`。**接线状态：Web 人审队列已接线；`gate_new_claims` 目前仅 dogfood 脚本/测试调用，未接入生产 distill/combine**。

## State and effects

- [implemented] **node**：track 由 unrouted→static/dynamic；decay_score 被 `update_decay` 刷新；changed/stale-cover 触发新版本 + baseline 重置；stale-purge / floor_hit / `archive --corpus` 触发 `archived_at`（退 due）；tombstone/restore 走版本链改 `deleted_at`，TTL 满且无引用才真删。
- [implemented] **review_queue**：unrouted 入 `classify`，到期 DISTILL/ABSTAIN 入队，人工定轨/复审后 resolve。`injection.py` 的 `detect_injection_markers` **只 detect/mark 五个危险写标记与提示注入话术、只留痕不拦截**；真拒写在 `mcp/handlers.py`（attribution 注入 → ValueError）与 `contract.py::is_blacklisted`（协议层拒接）。
- [implemented] **claim / modeling_artifact / context**：DISTILL 分支产出 claim（生产默认只入队）；结合算子 `apply_combine` 产出 artifact、装配走 `assemble_context` / `revert_assembly`；更高维提议只写 `proposal_log`，`create_higher_dim` 才落 context/transform。
- [implemented] **attention_observation**：每次复审累加日观测，是 `labeling_rate` 与预算估计的唯一外生锚；v2 后这些读数只进看板/仪表，**不再由复审标注改写 interval**；claim 忠实度人审走 R11 独立预算，不写本表。
- [implemented] **llm_call_score / interval_adjustment / node_history**：分别记录 LLM 调用、区间调整审计、双时态版本快照；`node_deletion_audit` 记墓碑/恢复/真删事件，真删被引用阻塞时写 `task_queue(tombstone_purge_blocked)`。
- [inference] 主链路对 `meta_claim.version_seq` 的 OCC 更新与 node 版本链是两条独立的并发控制路径，本页未逐行核对二者在并发复审下的先后关系。

## Failure or exit behavior

- [implemented] **分流离线**：`health()` 探活失败或 `llm_available=False` → 词法单信号 `lexical-only`；词法也无法判定 → `abstain-offline`；`chat_json` 返回 None/低置信/vague → `abstain-llm`。三种弃权都保持 unrouted 入队 classify，不阻断摄入。
- [implemented] **检索降级**：仅在注入 encoder 时走向量路；编码器抛 `EncoderError` → `degraded=True`，只返结构化结果，不返回空。MCP `zkc_query` 未注入 encoder，恒为纯结构化结果。
- [implemented] **蒸馏失败**：`validate_result` 不通过（引用缺失/JSON 非法）或 distiller 抛异常 → claim 不落库，`LLMCallScore` 仍记一条 `parse_ok=False` 读数，节点不 `mark_reviewed` 且回落 `review_queue(distill)` 可重试。
- [implemented] **终局 gate**：changed 缺 content、stale 缺/非法 branch、cover 缺 content、非内容类携带载荷 → `ValueError` 拒收（Human-only 约束）；HTTP 层映射 400。
- [implemented] **L3 停机**：标注率 `<70%` 且样本 `>=10` 才 gate closed、`adapt_interval` 不改写 interval；样本 `<10` 时 `rate=None`、gate open（warm-up 放行，不冻死）。
- [implemented] **调度触底**：`floor_hit`（`verdict=='too_late'` 且 interval 已触及 `MIN_INTERVAL_DAYS=0.25` 下界仍无法收缩）→ `archive` + `floor_hit_archive` 审计，节点退出 due 集合。
- [implemented] **MCP 黑名单**：`register_tool` 拒黑名单名（`distill/trigger`、`interval_adjustment`、`meta_claim`、`history/delete`、`history/update`），`contract.py::is_blacklisted` 另按词形匹配防换名；握手阶段 `_LazyStore`/`_LazyRouters` 不连库/Ollama。
- [implemented] **真删闸门**：墓碑未满 TTL 7d、非墓碑节点、三处引用任一命中 → 拒真删；引用命中写 `task_queue` 告警交 zj 人工裁决，不静默挂起。月扫失败被吞、不影响 daily 真值收口。

## Observable evidence

- [implemented] `zkc meter` / `zkc p64`：`calibration.py` 的 `build_report` / `build_p64_report` 从存储只读读数，与节点状态解耦。
- [implemented] `llm_call_score` 表 + `interval_adjustment` 表 + `node_history`：支撑调用成败、区间调整、版本演进三类回放。
- [implemented] `data/r14_telemetry.jsonl`（`r14_telemetry.py` 产出）+ `scripts/r14_status.py`：R14 延迟裁决读数。
- [implemented] `data/lexical_corpus.json`：LexicalRouter 标注语料，反映分流学习闭环的当前状态。
- [implemented] `node_deletion_audit` + `zkc tombstone sweep --dry-run` 报告：墓碑/恢复/真删事件与 eligible/blocked 时点读数，不作持续 proof。
- [evidence] verdict v2 真值回读一致性核对（结论见 `../zj-adr/0011-verdict-semantics-v2.md` §实现跟进）源自单时刻快照，仅作时点取证，不作持续 proof；持续回归依赖 `make mcp-gate` + `make invariant` + `scripts/zkc_authority_check.py`。

## Source map

- `../../src/zkc/cli.py` — CLI 入口 dispatch（daily/decide/meter/p64/archive/tombstone/embed）
- `../../src/zkc/ingest.py` — ingest_with_routing 写入闸 / resolve_classify 人工定轨
- `../../src/zkc/routing.py` — route_text / DecisionRouter / LexicalRouter / OllamaClient
- `../../src/zkc/decay.py` — refresh_decay / compute_decay_score / surface（阈值 SURFACE_THRESHOLD）
- `../../src/zkc/expiry.py` — route_expired / route_and_apply / apply_distill / apply_archive
- `../../src/zkc/distill.py` — distill_node / validate_result
- `../../src/zkc/llm.py` — ollama_chat / make_distill_llm（format:json）
- `../../src/zkc/encoder.py` — encode_texts（/api/embed）
- `../../src/zkc/search.py` — search（结构化 + 向量双路，默认 embedding 列）
- `../../src/zkc/scheduling.py` — interval 三层纯函数与落库编排 / l2_target / 标注率闸门
- `../../src/zkc/context.py` — assemble_context / propose_higher_dim_daily / create_higher_dim
- `../../src/zkc/cross_source.py` — apply_combine（发起式结合算子）
- `../../src/zkc/faithfulness.py` — gate_new_claims / adjudicate（claim 忠实度状态机）
- `../../src/zkc/embedding_backfill.py` — backfill_embeddings（zkc embed）
- `../../src/zkc/corpus.py` — archive_corpus（zkc archive --corpus）
- `../../src/zkc/tombstone.py` — mark_tombstone / restore_node（人环）
- `../../src/zkc/sweep.py` — sweep_tombstones（月度门闩 + TTL）
- `../../src/zkc/purge_gate.py` — check_purge_blockers / gate_and_report（引用闸门）
- `../../src/zkc/purge.py` — purge_node（真删 + 独立审计）
- `../../src/zkc/web/app.py` — capture_note（Web 摄入入口）
- `../../src/zkc/review.py` — decide_review（verdict v2 核心定义）
- `../../src/zkc/web/review.py` — 上述函数的 HTTP 适配（re-export back-compat）/ 到期分流 / 更高维 / 忠实度人审 / 墓碑端点
- `../../src/zkc/web/browse.py` — /browse 检索（4096 列、不脱敏）与产物浏览
- `../../src/zkc/transport/contract_v1.json` — MCP 工具白名单 / blacklist
- `../../src/zkc/transport/contract.py` — is_blacklisted 词形匹配（防换名）
- `../../src/zkc/transport/mcp_server.py` — McpServer 分发与黑名单拒接
- `../../src/zkc/mcp/wiring.py` — build_zkc_server composition root
- `../../src/zkc/mcp/handlers.py` — 五 tool handler（zkc_query 脱敏 / 注入拒写）
- `../../src/zkc/mcp/capture.py` — CaptureProfile / capture_documents / decay 初始化
- `../../src/zkc/mcp/injection.py` — detect_injection_markers（只留痕不拦截）
- `../../src/zkc/calibration.py` — build_report / build_p64_report

## Related authority

- [Data Storage](ta-data-storage.md) — 本链路所改变的状态的物理结构；`deleted_at` / embedding 双列 / `node_deletion_audit` 的列定义归该页，本页只写触发时机。
- [架构本体·调度与预算（原 §6.5 interval 三层）](../evidence/architecture-v1.2-source-2026-11-19.md) — L1/L2/L3 设计论证与阈值校准来源。
- [ADR-0011 verdict 语义 v2](../zj-adr/0011-verdict-semantics-v2.md)（accepted）与 [ADR-0012 规格](../zj-adr/0012-verdict-semantics-v2-spec.md)（spec-frozen）— 终局分支的语义定案与可测规格。
- [ADR-0013 墓碑软删 + TTL 真删](../zj-adr/0013-node-tombstone-soft-delete.md)（accepted）— 旁路 B 的语义定案（DI-5 被推翻），时点快照见该页 §实施跟进，不作持续 proof。
- [ADR-0008 过程权威边界](../zj-adr/0008-process-authority-boundary.md)（accepted）— evidence/过程态不作 proof 的约束来源。
