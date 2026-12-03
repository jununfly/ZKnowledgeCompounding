---
doc-kind: adr
authority: historical
status: accepted
---
# ADR-0022 · domain 胶合层 Destination 正式转 Rust（局部取代 ADR-0018「工具编码永久留 Python」）

日期：2026-12-02
状态：已接受（zj 2026-12-02 拍板翻案；Open-1/2 已拍板并随 sB 片落地、Open-3 已于 2026-12-03 收口；§六 连带回填已同日执行）。本 ADR 兑现 [ADR-0021](0021-domain-recording-seam-design.md) §五 预留的「另立 ADR」入口：三片（sA1/sA2/sA3）已于 2026-12-01 全部双证据收口，翻案条件成立。**翻 Destination ≠ 已接生产**——生产接线仍逐片受 §四 门约束，接线前的实质拓扑选择列 §五 开放决策。

## 决策摘要（现行权威）

1. **domain 胶合层默认 owner 翻正为 Rust**：`search` 双路 merge、`routing.route_text` 双信号 merge、`ingest_with_routing` 的字段映射 + VAGUE 入队 + 落库编排，语义权威以 Rust A-path unit（`unit-search-domain` / `unit-routing-domain` / `unit-ingest-domain`）为准。Python `src/zkc/search.py` / `routing.py` / `ingest.py` 就此从「生产 owner」退为「接线前现网实现 + 录制期唯一 oracle」——与 ADR-0019 对 `pg.py` 的处置同款句式。
2. **取代范围明示（三窄）**：① **仅胶合层**——provider 本体（Ollama HTTP / 采样语义、encoder 网络、tfidf 拟合）不翻，维持 ADR-0021 §决策摘要 3 的单一 Python 实现（**2026-12-02 §五 Open-1 拍板收窄：transport 段可由 Rust 实现、接线片完成后即生产 owner；「不翻」续存于采样等价与 oracle 角色——字面修订见 §五**）；② **仅 0021 §三 覆盖的三片**——0018 §一「工具编码」行内 `zkc_capture` success path 之外的其余项不自动翻案；③ **翻案不改存储面**——DB 读写副作用即 0019 已收口的访问层 A-path，本 ADR 只引用不复述。
3. **语义变更流程反转（owner 纪律）**：自翻正起，胶合行为（merge 分支、Node 字段映射、入队条件）的任何语义变更**先落 Rust 侧并补录制 case**，Python oracle 同步镜像；仅改 Python 而 Rust/金标不动的变更视同破坏真相源单点。`app replay` 全绿 + `make test` 671 OK 是双侧同演的持续门。
4. **覆盖缺口不阻塞翻案、但阻塞接线**：0021 §三 诚实登记的未覆盖分支（sA1 维度配对错降级、sA2 abstain-disagree / abstain-offline / llm-only、sA3 相应 merge 分支的 ingest 后果）在接线前不构成生产风险（现网仍 Python），但**任一生产调用点切流前必须先补录对应 case**——列入 §四 各片 DoD 前置。

## 一、前提成立（0018 §决策摘要 4 前置链闭合）

ADR-0018 判定 search/ingest/routing「不能仅凭代价翻案，须先有可固化录制缝」→ ADR-0021 确立缝方案（canned provider + provider 出参化，零生产源码改动）→ 三片各自 `app replay` 收口，**双证据**（stdout + effects 字节等价 + kill-switch 回退复证）：

| 片 | Rust unit | 形态 | 收口证据 | commit |
|---|---|---|---|---|
| sA1 search 双路 merge | `unit-search-domain::merge` | DSN + canned q 向量，结构化 + KNN 双序去重 + degrade | 228/228、fallback 0% | `cb8b11b` |
| sA2 routing 双信号 merge | `unit-routing-domain::merge` | 纯函数九参，复刻 `route_text:302-380` 全分支树 | 231/231、fallback 0% | `079b4fe` |
| sA3 ingest 全链 | `unit-ingest-domain::ingest` | 复用 sA2 merge + fresh-node INSERT（`pg.py:112-137`）+ VAGUE-only classify 入队（`pg.py:875-888`） | 234/234、fallback 0%、231 既有 `.effects` 逐字节不变（sentinel 谓词） | `2e5e0d6` |

三片公共门：`make test PY=.venv-zkc/bin/python` 671 OK；kill switch `RUST_ANYTHING_UNIT_*` 与（有 DSN 片）DSN-missing 回退均经 Python harness 字节等价。0019 已为「Destination 翻正 + 逐片证据门」建立先例（确定性 SQL 写面）；本 ADR 按同款模板处理胶合层——两者合取后，生产主链在 Python 侧只剩 provider 层与 transport 壳。

## 二、翻正后的归属矩阵（现行口径汇总）

| 层 | owner（本 ADR 后） | 生产现执行 | 依据 |
|---|---|---|---|
| provider 层（Ollama/encoder/tfidf 本体） | Python（单一实现，不迁） | Python | ADR-0021 §决策摘要 3 |
| domain 胶合层（merge / 字段映射 / 入队决策） | **Rust（语义真相源）** | **query + capture 面（MCP + Web）已 Rust 执行**（sB1a `e26b0d4` + sB1b `96aa84b`：`mcp_stdio` zkc_query 走 `search_domain::mcp_query` Rust A-path，与录制单元**共函数**；sB1b 含 opt-in encoder 召回；sB2：`zkc_capture` success path 走 `capture_domain::run_capture`，含 chat/health transport + 词法 fit + node INSERT/enqueue；sB3：web `POST /capture` 生产执行体同样走 `run_capture`——三写入口（MCP/Web/unit）单真相源，Web 壳本身维持 Python（Q2=C）） | 本 ADR 决策 1/4 |
| 存储访问层（SQL 读写面） | Rust | Rust（tk/rA 系列已收口） | ADR-0019 |
| 前门 transport（MCP stdio / CLI / Web 壳） | 维持 0018 口径：MCP=Rust 前门；Web=Python transport 壳（Q2=C，非迁移对象） | MCP stdio `zkc_query` 已由 sB1 接线走 Rust A-path；`zkc_capture` 前门已由 sB2 接线撤 not-ported（含 kill-switch 退路）；Web 壳维持 Python | ADR-0018 §五 E 项 |

> **sB1 收口对账（2026-12-02）**：§四 sB1a（等价接线）+ sB1b（Open-1(b) encoder 召回首个载体）均已达成并入 main，`mcp_query` 前门生产执行体由 Python 近似单路转为 Rust A-path（语义真相源）。本矩阵 query 面「生产现执行」随之翻 Rust；**capture/ingest 面「代码能力 ≠ 生产接线」caveat 不变**（§七），至 sB2/sB3。
>
> **sB2 收口对账（2026-12-02）**：§四 sB2 已达成（`zkc_capture` success path 接线撤 not-ported + `routing.py` env-proxy 同治，replay 250/250 / fallback 0%、`make test` 674 OK、三案 rust==oracle 字节等价；双退路实测）。capture 面生产执行体翻 Rust；**「代码能力 ≠ 生产接线」caveat 仅对 Web ingest 面（sB3 / Open-2）维持**。语料 `docs/plans/dp-driven/data-storage-domain/context-sB2.md`。
>
> **余留清单收口对账（2026-12-03，全项处置）**：
> 1. **`llm.py:64/:73` env-proxy 同源隐患——✅ 已同治**：`ollama_chat`/`ollama_reachable` 改走模块级 no-proxy `_OPENER`（对齐 `routing.py:57` / `encoder.py:30`），poison-env 防漂移测试 `tests/test_llm_no_proxy.py`（6 门全绿）。
> 2. **多 doc 混入空 title 分歧——✅ 已消除**：Python `capture_documents` 改为全量预校验（拒绝在先零写入），与 Rust 前门一致。
> 3. **decay UPDATE OCC 分歧——✅ 已消除**：Rust `capture_domain.rs` 补 `pg.update_decay` 同款轻量 UPDATE（`decay_score=0, version_seq+1` → 2），不弱化 capture「decay 初始化」契约。
> 4. **`valid_from` 时区分歧——✅ 已消除**：`ingest.py` 默认改 aware UTC（`datetime.now(timezone.utc)`，对齐 Rust `now_rfc3339()`）；防漂移测试 `tests/test_capture_divergence_fixes.py`。
> 5. **D2（Rust 前门不发 audit）——维持有意分歧**：协议面无差异；若后续接 audit sink 须回补（本条不变）。
> 6. **kill-switch 移除评估——条款未触发**：`WEB_CAPTURE`/`MCP_CAPTURE`/`MCP_ENCODER` 三阀维持；0019 §四 D 触发器（生产 Rust 数据路径稳定 ≥30 天，sB3 落地 2026-12-02）未到期，到期另行评估。
> 对应门实跑见收口当日 `make test` / `cargo test` / `app replay` 记录；本条不改动 §四已收口实证。
>
> **CI full job 红灯修复对账（2026-12-03，commit `978673b`）**：sB3（ticket:27）新增的 CI step `Web capture Rust front e2e` 是 CI **首次在 Linux runner 链接 `metrics-snapshot`**（此前 replay 属本地门，不在 CI），曝光了潜伏链接缺陷——20 个被 bin 以 rlib 链接的 crate 各自定义同名 `#[pymodule] _native`（`PyInit__native`，供各自 python face 的 cdylib 用），Linux lld 将 ≥2 个 pymodule object 拉进同一二进制即报 duplicate symbol；macOS 链接器不拉未引用 archive member，故本机门一直绿、CI 连红四票（自 sB3 `8814ab5` 起）。**修复口径**：pymodule 门控在 default-on 的 `python` feature 后（各 crate `[features] default=["python"]` + `#[cfg(feature="python")] native_module`；`rust/app` 依赖统一 `default-features=false` → bin 链接面零 pymodule；lib.rs 顶部条件 `allow(dead_code)` 仅 python off 时生效）——**python face 行为与产物零变化**（实证：cdylib 仍导出 `PyInit__native`）。**入册教训**：① Rust bin 与 python face 共用 crate 时，`#[pymodule]` 是 cdylib 专属面，bin 链接必须显式排除，不得依赖链接器行为差异；② 「本机 macOS 门绿」不能替代 Linux CI 链接验证——Rust 链接门（replay/e2e）自此起 CI 必跑（sB3 已达成）。门实跑：cargo build 0 警告 / cargo test 15/15 / replay 250/250 fallback 0% / make test 690 OK / mcp-gate OK；CI `47049393606` 6 job 全绿。

## 三、技术损益

| 项 | 收益 | 负债 |
|---|---|---|
| 胶合层 owner 翻 Rust | 0018 §二 认定的「双运行时主体」在**语义层**单点化——domain 行为真相源转 Rust，为 `zkc_capture` 去 not-ported、`zkc_query` 补全量 merge 的接线提供治理依据 | 语义变更流程反转带来双侧同步义务（决策 3）；未覆盖分支面须补录后才能接线；翻案而未接线期间「owner=Rust、执行=Python」的窗口须靠纪律而非进程边界保证 |
| 维持 0018 原口径（胶合永久留 Python） | 零新增维护 | 双运行时主体永久化；0021 已建立的缝与三片证据闲置 |
| 翻案且立即接生产 | 表面最彻底 | provider 供给拓扑未定（§五 Open-1）、Web 写入口处置未定（Open-2）——接线本身需新证据门，否决 |

**关键判断**：与 0019 同构——翻的是**归属与治理权**（谁定义语义、谁先改），不是当晚切换进程。「翻案成立」由缝方案 + 三片双证据支撑；「接线成立」另由各片 DoD 支撑。

## 四、接线门槛（生产 cutover 逐片 DoD）

- **sB1（2026-12-02 拍板拆票：sB1a 等价接线 + sB1b 启用新行为——避免「与 handlers 逐字节等价」验收被新行为污染）**。批准时点补充读码发现：Python `handlers.py:79` 同样**不注入 encoder**（`search.py:63` encoder=None 时 embedding 路整体跳过、非降级）——**两侧现状均为结构化单路、`degraded` 恒 false**；前门真实差异是缺 `private_claims` 脱敏拒绝分支与 `private_scope_denied` 埋点（`search_sql.rs:176-209` 对照 `handlers.py:68-95`），且 `zkc_capture` 现状根本不传 embedding（`capture.py:95-102`，生产新节点 embedding=None）。
  - **sB1a 等价接线（无 provider 依赖）**：`zkc_query` 分派臂改接 `unit-search-domain::merge` 的 no-encoder 分支（sA1 `no-encoder` 录制 case 已在先钉住该路径），补 `private_claims` 拒绝分支 + 埋点载荷。DoD：新增 MCP query 录制 case（public 结构化命中 / private_claims 拒绝 / scope 默认）与 Python handlers 逐字节等价；`app replay` 100% / fallback 0%；kill switch + DSN 回落保留。
  **✅ 已收口（2026-12-02）**：`search_domain::mcp_query_denial` + `mcp_query`（merge **no-encoder 语义权威** + decay round-3/refs 自**原列**再投影防二次舍入；legacy `run_mcp_query` 已删）——`mcp_stdio` transport 臂与单元前门**共函数**，修复「拒绝分支仅在单元面成立」的线上缺口（冒烟实证：无 DSN 下 private_claims 返回 deny 体，先于 DB 闸；public 线体 == golden 且紧凑序列化与 `json.dumps` 默认逐字节一致）；`RUST_ANYTHING_UNIT_MCP_QUERY`/DSN-missing harness 真回退补齐；3 金标（缺省 limit-20 / 空 q 跳过 ILIKE / limit=0 钳制）。读码修正入册：拒绝埋点**非 wire 可观察面**（生产未接 audit sink，`_emit(None)` no-op）——0022 本条 DoD 的「埋点载荷」据此收窄为 deny 体本身。`app replay` 234→**237/237、fallback 0%**、`make test` 671 OK、`make mcp-gate` 6 OK、cargo 0 警告。设计与实证细节：`docs/plans/dp-driven/data-storage-domain/context-sB1.md`。
  - **sB1b 启用 encoder 召回（Open-1(b) 裁定首个载体）**：为 MCP `zkc_query` 引入 embedding 候选召回（768/nomic，`search()` 默认 column）——**新行为，非等价迁移**。DoD：§五 Open-1(b) transport 方案落地且以 cassette/故障注入 case 钉住；补 sA1 缺口面（维度配对错降级，degrade 字符串口径依 transport 设计拍板）；正确性由录制 case + 本地 fake Ollama 定义，不以「对 Python 现网等价」验收（该行为 Python MCP 现网不存在）。
  **✅ 已收口（2026-12-02，commit `96aa84b` / PR #7 squash）**：§五 Open-1(b) 四项配套约束（①②③④）全部落地，dp-driven ticket 15–19 收口。逐项实证——
  ① **transport**（约束④/R19）：`units/encoder_transport.rs::embed_once` **手写极简 HTTP/1.1 over `tokio::net`**（`Connection: close` 读至 EOF + 超时），仅给现有 tokio 增 `net`/`io-util`/`time` feature，**零新 crate**（不触 `test_r19_guard`），与 `db.rs` current-thread runtime 共 `block_on`；只 POST `/api/embed`（`{model,input}`，`encoder.py:54` 同款形状）。
  ② **no-proxy**（约束②）：`TcpStream` 直连 base_url、绝不读 env `http_proxy`，对齐 `encoder.py:30` no-proxy opener；`routing.py:83/:105` 的 env-proxy 同源隐患**不在本票范围**，入册交 sB2。
  ③ **degrade 混合口径**（约束③）：条数/维度不符**镜像 `encoder.py:67/72` 模板字面**（纯 string format，与 oracle 逐字节等价）；网络/连接失败/超时/非 http/非 200 发**固定字面量** `embed 调用失败: transport error`（urllib 错误串环境相关、本就不可录制钉死 → 规范化并落文档）；降级只写 `degraded=true`+`degrade_reason`、绝不抛异常（承 sA1）。MCP 信封仅出 `degraded` 布尔、不出 `degrade_reason`（与 `handlers.py:94` `result["degraded"]` 一致）。
  ④ **cassette 钉法**（约束①）：`scripts/fake_ollama.py`（确定性 `/api/embed`，`--lead`/`--count`/`--dim` 变体做故障注入）+ `scripts/zkc_embed_transport.py`（Python oracle）；kill switch `RUST_ANYTHING_UNIT_ENCODER_TRANSPORT=original` → oracle 双证据、`RUST_ANYTHING_MCP_ENCODER=off` → 退「无 encoder 结构化单路」（实测与纯 no-encoder 查询字节等价）。
  **接线（单真相源）**：`search_domain::mcp_query` 经 **opt-in** `encoder` 入参调 transport，产 `encoder_vector`/`encoder_fail` 喂既有 `run_merge` embedding 分支——**只供数据、不动胶合**（context-sB1.md §41）；无 `encoder` 键 ⇒ sB1a 原路径 ⇒ **既有 8 项 `unit-mcp-query-*` 金标逐字节不变**（replay 实证无回归）。
  **金标 8 项**：`unit-encoder-transport-{embed-768,dim-mismatch,count-mismatch,dim-pairing,conn-refused}` + `unit-mcp-query-{embed-happy,embed-degraded,encoder-off}`。补 sA1 缺口面 = `dim-pairing`（列 4096 vs encoder 768 → 维度校验降级、不静默混用）。
  **门实跑**：`cargo build` 0 警告、`cargo test` 6/6（含列配对错）、`app replay` 237→**245/245、fallback 0%**、`make test` 671 OK；happy/dim/count/pairing 四类 Rust↔Python oracle **逐字节等价**，conn-refused **有意分歧**（③）。设计与实证细节：`docs/plans/dp-driven/data-storage-domain/context-sB1b.md`。**sB1 至此全链达成**（sB1a `e26b0d4` + sB1b `96aa84b`），dp-driven `complete-check` = is_complete。
  - **sB1c 契约暴露（§五 Open-1「MCP tool schema 暴露 encoder」后续项落地）**：sB1b 的 opt-in `encoder` 入参此前属「可达但未声明」——`validate_arguments` 忽略未知键故真发 `encoder` 能触发 embedding 召回，却不在 `contract_v1.json` 快照里，非可发现、不受契约治理的对外能力。**✅ 已收口（2026-12-02，commit `51dbeed` / PR #9 squash）**：`zkc_query.inputSchema.properties` += `encoder`（`{base_url, model, dim, column(enum `embedding`|`embedding_4096`), k, timeout}` 全可选，`required` 仍 `[query]` → 向后兼容）。**口径 i（zj 2026-12-02 拍板）**：本机 Ollama `/api/embed` 视为同机 IPC、**不算网络 egress** → `egress` 保持 `[]`、`trustBoundary`「零网络面」措辞不变，涟漪最小——仅 3 条快照派生录制 case（`contract_snapshot`×2 + `tool_schema("zkc_query")`×1）重录，其余 426 行字节不变；无 Python 测试/app-case pin 该属性集或 egress（`unit-mcp-exposure-attack-surface-table` 只含 name/kind/guard+egress，未变）。门实跑：transport-rs `build`+`diff` **429/429**、`app replay` **245/245 fallback 0%**、`cargo test` 6/6、`make test` 671 OK、`make mcp-gate` 6 OK。dp-driven ticket `20`（`sB1c-encoder-schema`）记档。至此 embedding 召回由「隐藏通道」升为对外契约声明的可发现面。
 - **sB2 `zkc_capture` success path 接线（撤 not-ported）——✅ 已达成（2026-12-02，dp-driven task 4 / ticket 21–24）**：`mcp_stdio` capture 臂改走 `capture_domain::run_capture` 单真相源（与 `unit-capture` 录制面共函数）：`/api/tags` health no-proxy 探活 + `/api/chat` decision transport（mirror `routing.py:80-113`，失败折叠 False/None 绝不抛）+ **`LexicalRouter` Rust 全量移植**（`capture_lexical.rs`，D3 拍板：tokenize/idf/质心/gate corpus-derived 中点校准/3 例冷启动；present 语义对齐 `build_routers`）+ sA2 merge 复用 + sA3 node INSERT / VAGUE enqueue SQL 复用；响应体字段序 == `capture.py:142-149`。**三项拍板**：D1 投影契约（录制面 `node_id`→`"<uuid>"`，生产响应体保持真实 uuid；node 行带 `@@ingest@@` sentinel 排除出 effects）；D2 Rust 前门不发 audit（协议面无差异，有意分歧）；D3 全量移植。**DoD 达成实证**：LLM decision + 词法预测真实 transport 供给；sA2 缺口面补录 `unit-routing-domain-{abstain-disagree,llm-only}`；三条主分支 MCP 端到端 case（`unit-capture-{commit-static,commit-dynamic,vague-enqueue}`）**rust==oracle 逐字节**；0019 §四4 同款双退路实测（`RUST_ANYTHING_UNIT_CAPTURE=original` → harness 字节等价；`RUST_ANYTHING_MCP_CAPTURE=off` → not-ported 文案逐字保留）。**门实跑**：`cargo build` 0 警告、`cargo test` 15/15、`app replay` 245→**250/250、fallback 0%**、`make test` **674 OK**（含 `routing.py` env-proxy 同治 3 条防漂移测试）。**DoD 部分延期（如实对账）**：DoD 原文三件套中的「encoder 向量供给」（DoD 第 1 条 "Open-1 拍板并落地 Ollama decision + 词法预测 + **encoder 向量**供给"）**本票未实现**——`capture_domain.rs` node INSERT 硬编码 `embedding NULL`，capture 面暂不触发 encoder 召回（该召回行为 Python capture 现网同样不存在，非等价回归）；延期理由：capture 面召回依赖已收口的 sB1b transport + merge embedding 分支接线，且属行为增强而非撤 not-ported 主线，记为独立后续子票（随 sB3/Open-2 一并评估）。余下三条主分支 gold 仍以 structured 路径钉住。语料 `context-sB2.md`。
- **sB3 Web capture 入口处置——✅ 已达成（2026-12-02，dp-driven task 5 / ticket 25–28；Open-2 拍板 = 选项 (ii) web 改经 Rust 前门）**：`web/app.py` `POST /capture` 生产执行体翻 Rust——`rust_front_selected()` 选型（kill-switch `RUST_ANYTHING_WEB_CAPTURE=off|original|0` > 注入缝（测试显式注入 store/routers）> DSN 缺失 > 二进制缺失，任一命中退 Python `ingest_with_routing` 双退路）→ subprocess `unit-capture capture --web_face`（与 MCP 共函数 `run_capture`，真实 uuid；`ZKC_RUST_CAPTURE_BIN` 可覆盖）→ adapter 投影回 web 摘要契约。同票补 sB2 延期项「encoder 向量供给」（ticket:28：`encoder` 对象 opt-in 走 sB1b `embed_once` → INSERT 带 embedding，Err → NULL 降级绝不抛，主阀 `RUST_ANYTHING_MCP_ENCODER` 同款）并纳入 `zkc_capture` 对外契约 schema（可选属性，required 不变）。**门实跑**：`cargo build` 0 警告、`cargo test` 15/15、`app replay` **250/250、fallback 0%**（既有金标零重录）、`make test` **684 OK**、e2e 三案 `make test-e2e-capture`（CI full job 同 target）实跑 OK。踩坑入册：create_app 原参遮蔽致选型假绿（ticket:26 e2e 首证作废重证）+ unit face JSON-array 契约。语料 `context-sB3.md`。

> **载体 closeout 对账（2026-12-02）**：dp-driven `data-storage-domain` 载体（task 0–5 全终态，
> complete-check is_complete）已收口——process-summary + metrics 导出后，逐字决策沉淀至
> [`docs/evidence/data-storage-domain-decisions-2026-12-02.md`](../evidence/data-storage-domain-decisions-2026-12-02.md)
> （§9 reflow 审计 30/30、calibration 仍 uncalibrated），语义结论即本 ADR §四/§五/§七，
> 载体目录（sqlite + sidecars + context md）物理删除；余留 6 项（llm.py env-proxy / 空 title
> 错误路径 / decay version_seq OCC / valid_from 时区 / 不发 audit / kill-switch ≥30 天评估）
> 在册于该 evidence 末节。
- 每片通用门：`app replay` 100% / fallback 0%、`make test` 671 OK、stdout+effects 双证、回退字节等价。

## 五、接线前待拍板的开放决策（不阻塞本 ADR 翻案）

- **Open-1 provider 出参的**生产**供给拓扑**：**已拍板 = (b) Rust 实现 provider transport（zj 2026-12-02）**。由此对本 ADR §决策摘要 2① 及 ADR-0021 §决策摘要 3 做如下**字面修订**：provider 层分两段——**transport 段**（Ollama `/api/tags`·`/api/chat` 与 encoder `/api/embed` 的 HTTP 调用、词法语料装载与 fit 调用装配）**可由 Rust 实现，接线片完成后即为生产 owner**；**采样语义段**（模型输出之非确定性、temperature）仍**不做等价主张**，录制期 oracle 仍由 Python canned 注入承担（0021 §二 录制纪律原样不变）。「provider 本体永久不迁」自此收窄为「**采样等价与 oracle 角色**永久不迁」。
  拍板接受的配套代价（入册为约束）：① transport 进入生产证明面——须以 cassette / 本地 fake Ollama / 故障注入 case 钉住；② Python 侧两套代理姿势不一致（encoder no-proxy opener vs `routing.py:83/:105` 裸 `urlopen` 随 env 代理），Rust 统一姿势由 sB1b 设计票定并落文档；③ `degrade_reason` 现为 `str(urllib 错误)` 字节串，Rust transport 的错误字符串口径在 sB1b 验收前须定；④ HTTP 客户端为新增依赖，选型须守 R19「依赖最少」并与 `db.rs` current-thread runtime 相处。落档：方案 (a) Python 薄适配器（原推荐，优势为零改判）与 (c) 递延**被否**。
  **✅ 四条约束已随 sB1b 落地（2026-12-02，commit `96aa84b`，§四 sB1b 同款实证）**：① cassette/故障注入 = `scripts/fake_ollama.py` + `unit-encoder-transport-*` 金标；② 代理姿势定稿 = query 侧 transport 统一 **no-proxy**（对齐 `encoder.py:30`），`routing.py` env-proxy 隐患**转记 sB2**（capture 侧 `/api/chat` 接线时同治）；③ degrade 口径定稿 = **混合口径**（条数/维度不符镜像 oracle 字面、网络失败发固定字面量 `embed 调用失败: transport error`）；④ HTTP 客户端选型 = **手写极简 HTTP/1.1 over `tokio::net`**，零新 crate、仅 tokio feature，与 `db.rs` current-thread runtime 共 `block_on`——守 R19、`test_r19_guard` 未触。**`zkc_query` 的 MCP tool schema 暴露 `encoder` 入参——已由 sB1c 落地**（2026-12-02，commit `51dbeed` / PR #9）：schema += `encoder` 全可选、`required` 仍 `[query]` 向后兼容；**口径 i**（zj 2026-12-02 拍板）本机 Ollama `/api/embed` 视为同机 IPC、不算 egress → `egress` 保持 `[]`、「零网络面」措辞不变，仅 3 条快照派生录制 case 重录。详见 §四 sB1c 子票与 §七「sB1c 口径 i 边界」。
- **Open-2 Web capture 写入口**——✅ 已拍板（2026-12-02，zj）：**(ii) web 改经 Rust 前门**；(i) 豁免留痕（caveat 不消除，与「定 Destination、逐片接生产」相悖）、(iii) 写入口收敛 MCP（伤 web 快捕获 UX，web 读面骨架 P4.2/P5.2 不动无必要）均否决。已随 sB3 落地（§四）。
- **Open-3 补录面清单**——✅ 已收口（2026-12-03）：sB1/sB2/sB3 各片开票时均已逐片定最低录制覆盖面（缺口面补录 + 双退路实测 + fuzz 对照未引入，各片 context-*.md 与 §四实证为准），三片全收口后本项无余留。

## 六、批准后连带动作（拍板接受后执行）

**（2026-12-02 执行记录：第 1–4 项已随批准落地；第 5 项按口径未动。）**

1. 本 ADR 状态 proposed→已接受（记 zj 拍板日期）。
2. ADR-0018：头部加「局部更新（ADR-0022）」blockquote；§一「工具编码」行现行处置改为「胶合层 Destination 已翻 Rust、接线待 0022 §四」；§决策摘要 4 括注「切片 sA1–sA3 尚未开工」系过时陈述，更正为「三片已收口」。
3. ADR-0021：§三 末行与 §五「尚未发生」处回链「已经 ADR-0022 正式翻案（2026-12-__）」。
4. `ta-data-storage.md` §79 与 `ta-data-flow.md` §21：「未翻 Destination / 条件已具备（尚未发生）」→「owner 已翻 Rust（ADR-0022），生产接线待逐片门」。
5. `docs/README.md` Decisions 索引历史上未收录 0019–0021；0022 收录与是否补录属文档治理口径，本 ADR 不擅自改。

## 七、诚实边界（本 ADR 不冒充的事）

- 本 ADR **定 Destination，逐片才接生产**：**sB1 已收口接线**（`mcp_stdio` zkc_query 走 Rust `mcp_query` A-path，含 sB1b opt-in encoder 召回，并已于 sB1c（`51dbeed`）将 `encoder` 正式纳入 `zkc_query` 对外契约 schema——口径 i，见下条；§四 ✅）；**sB2 已收口接线**（§四 ✅，capture 面翻 Rust，capture 侧 `/api/chat`+`/api/tags` transport 与 `routing.py` env-proxy 同治均落地）；**sB3 已收口接线（§四 ✅，Open-2 拍板选项 ii）**——**「代码能力 ≠ 生产接线」caveat（0018 §三）已全清**：query 面（`zkc_query` → Rust `mcp_query`）+ capture 面（MCP `zkc_capture` 与 Web `POST /capture` → 共函数 `run_capture`）三写入口生产执行体均翻 Rust（Web 壳本身维持 Python，Q2=C 口径不变）；`make test`（684 OK）+ `make test-e2e-capture`（CI full job 同 target）钉住语义。
- **sB1c 口径 i 边界**：`zkc_query` 对外契约自 sB1c 声明 `encoder` 后，query 面**可选**触发对 `127.0.0.1:11434` `/api/embed` 的本机 TCP 调用；依口径 i（zj 2026-12-02）记为同机 IPC、**不折入 `egress`**（契约快照 `egress` 保持 `[]`）——「零网络面」指**无对外网络出口**，不含本机 encoder 回环。embedding 候选经 sB1a 投影层仍只出 `node_id/title/track/decay_score/source/evidence_refs`、不带 content，injectionGate ②（私人 claim 不出 zkc_query 响应体）不因 sB1c 放宽。**代价出账（sB2）**：§五 Open-1 约束②的 `routing.py` env-proxy 隐患**已同治落地**（模块级 `_OPENER = build_opener(ProxyHandler({}))`，`health()`/`chat_json()` 改走 no-proxy opener，poison-env 防漂移测试 3 条；`llm.py:64/:73` 同源隐患余留另票）。
- 不主张「Rust 与 Python 对真模型输入等价」——该命题无定义（0021 §五原样继承）；等价主张仅覆盖「给定同一 provider 输出的胶合层」。
- **sB1a 已把前门 `zkc_query` 的 structured 面与 Python `handlers` 逐字节钉为等价**（§四 sB1a ✅：deny 体 + 3 金标 + 既有 6 项逐字节不变）——原「未被任何 case 钉住」的前门缺口在**等价接线层已闭合**。sB1b 的 embedding 召回是**有意新行为**（Python MCP 现网不存在该面），依 §四 sB1b DoD「不以对 Python 现网等价验收」，其正确性由 `unit-encoder-transport-*` / fake-Ollama 金标 + 故障注入定义——**既非遗留缺口、也不主张对真模型输入的 Rust↔Python 等价**（承本节第二条与 0021 §五）。
- provider 层、Web transport 壳、`size`/迁移执行器等 benefit-gated 部件的归属判定均不变。
- 若 zj 拍板不翻（维持 0018 原口径），本 ADR 作废留档，三片证据仍以 0021 §三 ✅ 口径存世，不产生任何代码动作。

## 验证证据（决策时点）

- `rust-anything app replay`：**234/234、fallback 0%**（sA3 收口时点实跑，含 231 基线非扰动复证）；`make test PY=.venv-zkc/bin/python`：**671 OK**；kill-switch 与 DSN-missing 双退路 stdout+effects 字节等价。
- 三片提交：`cb8b11b`（sA1）、`079b4fe`（sA2）、`2e5e0d6`（sA3）。
- 前门现状读码：`mcp_stdio.rs:287-294`（zkc_query 单路近似）、`:309-331`（capture not-ported）；Python 对照 `handlers.py:68-95`、`web/app.py:20/:103`。
- 本 ADR 为 doc-only，未改源码。
