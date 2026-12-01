# sA3 · ingest_with_routing 全链（组合 sA1/sA2 + 新写 INSERT 面）

ADR-0021 切片 sA3。目标：把 `zkc.ingest.ingest_with_routing`（`src/zkc/ingest.py:104-140`）以
Rust A-path unit 复刻，provider 出参化（ADR-0021 §二）——LLM decision dict、词法预测（信号 B）、
canned embedding、固定 `valid_from` 时钟字面都作为 unit 入参；provider 本体（Ollama HTTP / 采样 /
tfidf 拟合 / encoder 网络）不参与录制。**本片是 sA1–sA3 中唯一带 DB 写副作用的 domain 片**，
组合了 sA2 的 merge 与已收口的存储写面，但引入了一个既有写面未覆盖的新形态（见「写面缺口」）。

## 契约源（生产 Python，不改 — oracle 不变式安全）
- `src/zkc/ingest.py:104-140` `ingest_with_routing(*, title, content, text_for_routing,
  decision_router, lexical_router, llm_available, valid_from, embedding, store)`
  → `(Node, RoutingResult)`。
- `:125` 路由文本 = `text_for_routing if not None else title + (" " + content if content else "")`。
  但 `route_text` 在 sA2 出参化下 **不消费 text**（decision/词法结果已固化）→ 文本仅作 Node.title/content，
  不进 merge。
- `:126-128` `routing.route_text(text, decision_router, lexical_router, llm_available=...)` —— 复用 sA2
  `unit-routing-domain::merge` 的入参形态（decision / llm_available / client_healthy / llm_gate /
  lexical_present / lex_track / lex_conf / lex_gate / require_dual）。
- `:129-136` Node 字段映射（决定 node 落库的确定性列）：
  - `track = result.track`（merge 输出，确定）
  - `routing_confidence = result.llm_conf if result.track != VAGUE else None`（`:135` 分支）
  - `valid_from = valid_from or datetime.now()`（`:133`，本 harness 显式传固定字面 → 无时钟非确定性）
  - `embedding = embedding`（canned 向量透传，pg 侧 `::vector` 落列）
  - title/content 入参原样。其余列走 `models.Node` 默认（`decay_score=0.0`、`version_seq=1`、
    review_interval/archived/deleted=None，models.py:61-77）。
- `:137` `store.nodes.save(saved)` → 见「写面缺口·node 新行 INSERT」。
- `:138-139` **仅当 `result.track == VAGUE`**：`store.review_queue.enqueue(saved.id, CLASSIFY_ACTION='classify', reason=result.aborted)`
  （`:100-101`、pg.py:875-888）；非 VAGUE 不入队。
- `VAGUE = "unrouted"`（routing.py:40）。`CLASSIFY_ACTION = "classify"`（ingest.py:101）。

## 写面缺口（本片独有的 byte parity 雷区 — 先例里没有）
sA1（search merge）、sA2（routing merge）都无 node 新行写入；tk1 版本链写面复刻的是 `save()` 的
**UPDATE 分支**（pg.py:138-178，作用于既有 fixed-id 行）。而 `ingest_with_routing` 构造的是
`Node(id=None)` → `save()` 走 **INSERT 分支**（pg.py:112-137），`review_queue.enqueue` 也是新行 INSERT
（pg.py:879）。两处 id 列默认 `gen_random_uuid()`（migrations/0001:42、:171），**随机值**：
- `dump.sh`（`rust/metric-app/dump.sh`）的 effects 含 `SELECT 'node', id, track, decay_score,
  (archived_at IS NOT NULL) FROM public.node ORDER BY id` —— 新行随机 id 会进 effects，Python oracle
  单次录制与 Rust 重放不可能生成同一随机 id → effects 不可能字节等价。
- review_queue 不在 dump.sh 中（同 resolve 片先例 zkc_review_queue.py:42-53「写不入 dump，靠
  resolve-then-list 在 stdout 观察」）；但 enqueue 后若 list 回新行，其随机 id 会穿 stdout → 同样破等价。

**结论**：随机新行 id 既不能穿 effects，也不能穿 stdout。既有写面对随机 UUID 的统一处置 =
计数/确定列投影、id 不穿契约（orchestrate.rs「随机 UUID 不穿 stdout 契约（计数投影）」；ADR-0019 §39）。

## 处置方案（唯一需 Human 拍板处，见下）
### effects 面（node 新行）
- 生产 `save()`/`enqueue()` 内部 `self._conn.commit()`（pg.py:178、:886）→ **无法回滚**（回滚须改写生产
  = 违 oracle 安全）。故两侧都会真提交新行 → effects 必然多一行。
- 方案 A（推荐，oracle 安全 + 对 231 基线非扰动）：`dump.sh` 的 node 查询加一个 **sentinel 排除谓词**
  （如 `WHERE title NOT LIKE '@@ingest@@%'`），sA3 的 case 用带 sentinel 前缀的 title 造新行 → 新行被
  effects 排除、随机 id 不穿 effects；且**无任何既有 case 的种子行命中该谓词**（种子 title 为 `seed-N`）→
  231 既有 `.effects` 逐字节不变。新行的确定性契约（track/routing_confidence/valid_from 等）改由 stdout 承载。
- 方案 B（否决）：in-txn 投影后回滚 —— 与生产内部 commit 冲突，须动生产源码，破 ADR-0018 Q3=C。

### stdout 面（写后读，随机 id 全不穿）
组合投影（harness 与 Rust 两侧同源、字段序即契约序）：
1. **RoutingResult**（复用 sA2 的 8 字段序：track, confidence, llm_track, llm_conf, lexical_track,
   lexical_conf, source, aborted）。
2. **node 读回**（按 sentinel title 过滤定位新行，取确定列，**不含 id**）：track / routing_confidence /
   valid_from（固定字面 iso）/ title / content / decay_score / version_seq / `embedding_present`（bool，
   不穿向量本体）。
3. **review_queue 观察**（enqueue 后回读，**不含 id/node_id**）：本次是否新增一条 open classify ——
   投影为 `classify_open_delta`(int) + 该条 `action`/`reason`（reason=result.aborted，确定串）。
   用「enqueue-then-list-by-sentinel-node 计数」而非 id 列表，避免随机 id 穿契约。

## 出参化后的 unit 入参（两侧同源）
merge 九参（同 sA2 context.md:23-26）+ `title(str)`、`content(str|null)`、`valid_from(ISO 字面)`、
`embedding(number[]|null)`。text 不进 merge。

## 分支覆盖（录制 case，≥3）
- `ingest-commit-static`：merge→track=static（非 VAGUE）→ node 落库 track=static、routing_confidence=llm_conf、
  **不入队**（classify_open_delta=0）。
- `ingest-commit-dynamic`：track=dynamic 同理，验 routing_confidence 透传。
- `ingest-vague-enqueue`：merge→VAGUE（如 abstain-llm）→ node.track=unrouted、routing_confidence=None、
  **入队一条 classify**（reason=aborted 字面，classify_open_delta=1）。
- （可选补面）`ingest-empty-embedding`：embedding=None → embedding_present=false，验 ::vector 空列两侧一致。

## 边界（byte parity 雷区，承接既有实跑经验）
- `routing_confidence = result.llm_conf`（非 result.confidence！`:135` 用的是 llm_conf 字段），
  且仅 track≠VAGUE 时非 None。Rust 须原样透传 llm_conf（select 无算术重组，同 sA2 浮点直传口径）。
- VAGUE 判定 = `result.track == "unrouted"`（`:138`），非 aborted 非空 —— 弃权来源可能是 abstain-llm /
  abstain-disagree / abstain-offline，但入队条件只看 track==VAGUE；reason 取 result.aborted（可能 None）。
- `valid_from` 固定字面两侧同式呈现（Python `datetime.isoformat()` vs Rust 原样字面透传，避免二次格式化漂移）。
- embedding 落库走 `_vec_to_sql` 的 `repr(float(x))` 形态（同 tk3 坑），但 **embedding 不进 stdout/effects**
  （仅 embedding_present bool），故不构成浮点穿契约面。
- 随机 id / created_at / tx_from 一律不穿契约。

## 先例对齐
- sA2 `unit-routing-domain`（079b4fe）：独立 front-door（不扩 unit-routing），merge 逻辑在
  `routing_domain::run_merge`（rust/app/src/units/routing_domain.rs:65）。sA3 复用该函数产 RoutingResult，
  不再重算 merge。
- sA1/tk1 node 写面（cb8b11b / ADR-0019）：`node_save.rs` 提供 sqlx 写面范式（pool 复用 `crate::db::acquire`、
  事务、确定列投影、`NsErr::Plain` exit 1 字面）；sA3 的 INSERT 分支与 enqueue 需**新增**，
  落点建议：并入 `node_save.rs` 新 fn（`insert-new` / `enqueue-classify`）或新建 `ingest_domain.rs` 自持写 SQL。
- dispatch 接线范式：`mod.rs:512-521`（纯函数无 DSN 回退） vs `mod.rs:476-486`（有 DSN + kill switch）——
  sA3 **有 DB**，走 node-save 同款：`RUST_ANYTHING_UNIT_INGEST_DOMAIN` kill switch + `dsn.is_none()` 回退到
  `zkc_ingest.py` harness；`cli.rs:39` 后加 `unit-ingest-domain`；`mod.rs` 加 `mod ingest_domain;` + dispatch 臂。

## 双闸 DoD
- `rust-anything app replay . --build rust/app/target/debug/metrics-snapshot`：**231 → 231+N，fallback 0%**。
- `make test PY=.venv-zkc/bin/python`：**671 OK**（dump.sh 改动须证明对既有 case 非扰动）。
- kill switch `RUST_ANYTHING_UNIT_INGEST_DOMAIN=original` 经 harness 回退，字节等价（含 bool 以 "true"/"false"
  字符串携带，同 sA2 harness_fallback 口径）。
- 收口后：ADR-0021 §三 sA3 打 ✅ + `ta-data-storage.md`/`ta-data-flow.md` 条目回填；三片全绿后可另立 ADR
  把 domain 胶合层 Destination 正式转 Rust（触及 ADR-0018 §一）。
