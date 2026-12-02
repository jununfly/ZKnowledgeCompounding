---
doc-kind: adr
authority: historical
status: accepted
---
# ADR-0021 · domain「可固化录制缝」：可行性确认与缝方案设计（search/ingest/routing）

日期：2026-12-01
状态：已接受（C 项技术方案：可行性 = **已具备**，缝已在代码里，缺的只是录制纪律；本 ADR 定方案与切片 DoD，**不翻 Destination**——domain 逐片转 owner 仍须各自收口证据）

> **2026-12-02 局部更新（ADR-0022）**：① §三 预留的「另立 ADR 翻 Destination」已经 [ADR-0022](0022-domain-glue-rust-destination.md)（accepted，zj 2026-12-02）履行——三片收口后胶合层 owner 正式转 Rust；② §决策摘要 3「provider 本体永久不迁」由 ADR-0022 §五 Open-1 拍板**字面收窄**：transport 段（Ollama/encoder HTTP 调用、语料装载）可由 Rust 实现并于接线片后为生产 owner，「永久不迁」续存于**采样等价主张与录制期 oracle 角色**——本 ADR §二 录制纪律与胶合层等价口径不变。

## 决策摘要（现行权威）

1. **「可固化录制缝」不需要新建注入架构**：实跑核查证实三个 domain 入口的非确定性来源**已经全部是注入点**——`search(encoder: Optional[Encoder])`（`src/zkc/encoder.py` 协议）、`DecisionRouter(client: ChatClient)`、`ingest_with_routing(decision_router=, lexical_router=, llm_available=, valid_from=, embedding=, ...)`。固化缝 = **在既有协议边界上放确定性录制替身（canned provider）**，不触生产源码（oracle 不变式安全，满足 ADR-0018 Q3=C「录制前不得改写 Python 测试/实现」）。
2. **移植形态定案为「provider 出参化」**：Rust A-path unit 不实现 provider、不接 cassette 查表——unit 契约直接把 provider 输出（embedding 向量 / LLM decision dict）作为入参，与现有 JSON argv bridge 同构。Python 侧 oracle 用同一 canned 值经 monkeypatch/注入跑生产 domain 代码，两侧输入逐字节同源。
3. **provider 本体（Ollama HTTP、模型采样、encoder 网络）永久不迁**：归 provider 层（ta-data-storage Scope `[out of scope]` 同口径），本方案不主张对其做任何 parity；「等价」声明只覆盖 domain 胶合层。
4. **切片与 DoD**（沿用 ADR-0019 §四同款双闸）：sA1 search 双路 merge → sA2 routing 双信号 merge（词法信号 B 已迁，`unit-routing` 在先）→ sA3 ingest_with_routing 全链（依赖 sA1/sA2 + 已收口的存储读写面）。每片门：`app replay` 100% / fallback 0% + 不变式等价，之前 Python 仍 owner。

## 一、实证：缝在哪里（本会话读码定位）

| domain 函数 | 非确定性来源 | 注入形态（现状） | 固化手段 |
|---|---|---|---|
| `search.search` | ①`encoder.encode(q)`（网络/模型）② 降级分支（encoder 抛 `EncoderError`） | `encoder: Optional[Encoder]=None` 形参 | canned encoder：固定 `q→vector` 映射 + 可编程抛错（覆盖 degraded 路径） |
| `routing.DecisionRouter.predict/route` | `client.chat_json`（Ollama 采样） | 构造注入 `client: ChatClient` | canned client：`text→decision dict` 固定映射（含 vague/None 分支） |
| `ingest.ingest_with_routing` | ①`valid_from=datetime.now()` ②embedding ③双 router | `valid_from=`/`embedding=` 形参可显式传入；router 对象注入 | 固定时钟字面 + canned 向量 + canned routers（`llm_available: bool` 已把 LLM 可用性显式化为入参） |
| `ingest.list_due_for_review` | `as_of or datetime.now()` | `as_of` 形参 | 固定字面（先例：`zkc_scheduler_due.py --as-of` 已如此录制） |

**结论**：无任何缝藏在函数体深处需要重构——全部在签名上。这是可行的充分条件，且成本≈零。

## 二、录制协议（canned provider 纪律）

1. **canned 值来源**：允许且推荐先用真 provider（真 Ollama/encoder）对固定输入各采一次，把 `输入→输出` 固化为 fixture JSON（`docs/evidence/` 或 case 附带文件）；此后所有录制/回放只用 canned 值，真 provider 不再参与——模型漂移不影响既有 case。
2. **oracle 侧**：harness（process-only，同 `zkc_node_save.py` 模式）以注入方式把 canned provider 交给**未改动的生产 domain 函数**跑，产出 stdout 契约。
3. **Rust 侧**：unit argv 直接携带 provider 输出（向量/decision dict/时钟字面），重放同一胶合逻辑；DB 副作用走已收口的读写面 A-path，effects dump 对照。
4. **诚实限定**：canned 覆盖 = 录制输入集上的胶合等价；新输入需新录制（与全部既有 app-cases 的有限覆盖同一性质）。temperature/采样语义不在证明范围内——这正是「缝被固化」的含义。

## 三、切片 DoD 与顺序

- **sA1 search 双路 merge**（结构化读面 rA 系列 + embedding 召回 `search_embedding` 均已在先）：输入 = canned q 向量 + DB 态；契约 = hits 序/`structured_count`/`embedding_count`/`degraded`/`degrade_reason`；须覆盖 encoder 抛错降级路径与 column/维度配对错降级。
  **✅ 已收口（2026-12-01）**：harness `zkc_search.py --mode merge`（canned encoder 注入生产 `search.search`，零生产源码改动）+ Rust `unit-search-domain::merge`（复用 `search_sql::run_query` 结构化面 + 全列 KNN + 双序去重 + degrade 字面）；3 case（both/degraded/no-encoder）+ kill switch 回退字节等价；`app replay` 225→**228/228、fallback 0%**、`make test` 671 OK。column/维度配对错路径未单列 case（维度不符会走 psycopg 操作错误而非 EncoderError，降级语义不覆盖——留 sA2 或后续 fuzz 补面）。
- **sA2 routing merge**：`unit-routing`（TF-IDF 信号 B）已收口；本片只补「信号 A decision dict × 信号 B × gate 阈值」的 merge 三分支（track 落定/vague 弃权/unrouted），decision dict 为入参。
  **✅ 已收口（2026-12-01）**：harness `zkc_routing.py --mode merge`（`CannedClient`+`CannedLexical` 注入生产 `routing.route_text`，provider 出参化，零生产源码改动）+ Rust `unit-routing-domain::merge`（纯函数，复刻 `route_text:302-380` 全分支树——health 自动降级/离线词法兜底/在线弃权-LLM/dual-agree 提交/弃权-不一致/单信号 llm-only；confidence 仅 select/min 无算术重组）；独立 front-door `unit-routing-domain`（不扩 `unit-routing`，避免 kill switch 误路由 merge 到 spike-15 tfidf 别名）。**无 DSN 门**（route_text 纯，回退仅 kill switch → `fallback 0%` 恒成立）。3 case（dual-agree / abstain-llm / offline-lexical-via-health）+ `RUST_ANYTHING_UNIT_ROUTING_DOMAIN` 回退字节等价；`app replay` 228→**231/231、fallback 0%**、`make test` 671 OK。abstain-disagree / abstain-offline / llm-only 分支由 Rust 代码逐条对齐 `route_text` 行号锁定，未单列录制 case（同 sA1 dim-mismatch 留后续 fuzz 补面口径）。
- **sA3 ingest_with_routing**：组合 sA1/sA2 输入形态 + 固定 `valid_from` + canned embedding，产出 = node 落库（版本链写面已收口）+ review_queue classify 入队；契约投影用既有「写后读」组合模式（effects + stdout 双证）。
  **✅ 已收口（2026-12-01）**：harness `zkc_ingest.py --mode ingest`（复用 sA2 的 `CannedClient`+`CannedLexical` 注入生产 `ingest.ingest_with_routing`，`valid_from` 固定字面 + canned embedding，零生产源码改动）+ Rust `unit-ingest-domain::ingest`（**复用 `routing_domain::run_merge` 产 RoutingResult**，再复刻 ingest 的两处写副作用：fresh-node INSERT（`pg.py:112-137` 的 INSERT 分支——**非** tk1 已迁的 UPDATE 分支）与仅 VAGUE 时的 `review_queue` 'classify' 入队（`pg.py:875-888`）；`routing_confidence = llm_conf` 且 VAGUE→NULL，按 `ingest.py:135` 非 `confidence`）。本片是 ADR-0021 三片中**唯一带 DB 写副作用**的 domain 片：新行 `gen_random_uuid()` id 不穿契约——fresh node 由 `dump.sh` 加 `@@ingest@@` title sentinel 谓词排除出 effects（title 非 dump 列 → 231 既有 `.effects` 逐字节不变，Human 拍板方案 A），确定列（track/routing_confidence/decay/version_seq/content/embedding_present + `valid_from = 字面::timestamptz` bool）与 classify 入队（open_count/action/reason）走 stdout 写后读投影；`real`→`::float8`、`track_kind`→`::text` 对齐两侧。3 case（commit-static / commit-dynamic[768d 向量] / vague-enqueue）+ `RUST_ANYTHING_UNIT_INGEST_DOMAIN` 与 DSN-missing 回退字节等价；`app replay` 231→**234/234、fallback 0%**、`make test` 671 OK。abstain-disagree / llm-only 等 merge 分支的 ingest 后果由 `run_merge` 复用承自 sA2，未单列录制 case（同 sA1/sA2 留后续 fuzz 补面口径）。
- 每片完成后：`ta-data-storage.md`/`ta-data-flow.md` 对应条目回填，三片全收口后可另立 ADR 把 domain 胶合层 Destination 正式转 Rust（届时才触及 ADR-0018 §一「工具编码」行）。**（2026-12-02 兑现：三片全绿后 [ADR-0022](0022-domain-glue-rust-destination.md) 经 zj 拍板接受，胶合层 Destination 已正式转 Rust；生产接线按 0022 §四 sB 门逐片推进。）**

## 四、技术损益

| 项 | 收益 | 负债 |
|---|---|---|
| 本方案（canned 缝 + 出参化移植） | 不需要任何生产源码重构即可开始；oracle 保持生产 Python 原实现；与既有 A-path 基建（契约 harness、app-cases、db.rs）完全同构 | canned fixture 需随输入面扩充维护；证明范围限定于胶合层（provider 本体仍双栈——但它本就只有一份 Python 实现，无并行维护面） |
| 替代路线：真实模型逐次对照 | 无 | 不可行——采样非确定性使字节 parity 无定义，ADR-0018 已据此判「不可仅凭代价翻案」 |
| 替代路线：Rust 内嵌 provider 实现 | 表面上"更彻底" | 把网络/模型不确定性引入证明面，parity 无定义；违背 provider 层边界 |

## 五、诚实边界（本 ADR 不冒充的事）

- 本 ADR 是**方案与可行性判定**，不是 domain 迁移完成声明；收口进度以 §三 各片 ✅ 为准（截至 2026-12-01：**sA1/sA2/sA3 三片均已 `app replay` 收口**）。三片全绿只证「给定 provider 输出两侧胶合等价」，**不等于** domain Destination 转 Rust——转 owner 仍须**另立 ADR**（本 ADR §四 的「另立 ADR」条件自此具备；**2026-12-02 已经 [ADR-0022](0022-domain-glue-rust-destination.md) 履行——胶合层 Destination 正式转 Rust，本 ADR 各诚实限定由该 ADR 原样继承**）。
- 不主张「Rust 与 Python 对真模型输入等价」——该命题无定义；主张的是「给定同一 provider 输出，两侧胶合逐字节等价」。
- provider 层（含 `zkc_capture` success path 的 `not-ported` 现状）不在本方案移植范围。
- 与 ADR-0018 的关系：本 ADR 兑现其 §决策摘要 4 为 domain 翻案预留的前置——「须先有可固化录制缝的技术方案」；前置自此**成立**，但翻案仍需逐片证据 + 新 ADR。

## 验证证据（决策时点）

- 注入点实跑核查：`src/zkc/search.py:40`（encoder 形参）、`src/zkc/routing.py`（`DecisionRouter.__init__(client)`）、`src/zkc/ingest.py:104-115`（六项注入形参）——本会话读码确认。
- 时钟/字面固化先例：`zkc_scheduler_due.py --as-of`、`zkc_node_save.py --at`（既有 case 已按此录制）。
- 双闸基线沿用：写面 tk1–tk4 + 读面 rA1–rA5 收口，`app replay` 225/225、fallback 0%；`make test PY=.venv-zkc/bin/python` 671 OK。
- 本 ADR 为 doc-only，未改源码。
