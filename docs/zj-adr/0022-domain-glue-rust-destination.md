---
doc-kind: adr
authority: historical
status: accepted
---
# ADR-0022 · domain 胶合层 Destination 正式转 Rust（局部取代 ADR-0018「工具编码永久留 Python」）

日期：2026-12-02
状态：已接受（zj 2026-12-02 拍板翻案；Open-1/2/3 未拍板，留待各接线片前另定；§六 连带回填已同日执行）。本 ADR 兑现 [ADR-0021](0021-domain-recording-seam-design.md) §五 预留的「另立 ADR」入口：三片（sA1/sA2/sA3）已于 2026-12-01 全部双证据收口，翻案条件成立。**翻 Destination ≠ 已接生产**——生产接线仍逐片受 §四 门约束，接线前的实质拓扑选择列 §五 开放决策。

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
| domain 胶合层（merge / 字段映射 / 入队决策） | **Rust（语义真相源）** | 仍 Python，至 §四 各片接线门达成 | 本 ADR 决策 1/4 |
| 存储访问层（SQL 读写面） | Rust | Rust（tk/rA 系列已收口） | ADR-0019 |
| 前门 transport（MCP stdio / CLI / Web 壳） | 维持 0018 口径：MCP=Rust 前门；Web=Python transport 壳（Q2=C，非迁移对象） | 现网 | ADR-0018 §五 E 项 |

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
- **sB2 `zkc_capture` success path 接线（撤 not-ported）**：现状 `mcp_stdio.rs:309-331` 仅复刻 pre-ingest 校验，成功路显式报「ingest path not ported（uuid4/now/Ollama — Q5 write boundary）」。本 ADR 后该阻塞的**录制可证部分已消解**（sA3），生产期 uuid4/now 由 Rust 侧直接生成（随机性/时钟是录制期命题，非生产障碍）。DoD：Open-1 拍板并落地 Ollama decision + 词法预测 + encoder 向量供给；补 sA2/sA3 缺口面（abstain-disagree / llm-only 及对应 ingest 后果）；三条主分支（commit-static / commit-dynamic / vague-enqueue）的 MCP 端到端 case 过 `app replay`；0019 §四 第 4 条同款退路与移除触发器条款适用。
- **sB3 Web capture 入口处置**：`web/app.py:20/:103` 现调 Python `ingest_with_routing`，属 Q2=C 非迁移对象——翻案后该路径成为**已翻面的胶合层的现网执行体**。处置选项见 Open-2，未拍板前 web 维持现网运行，由 `make test` 钉住其与 Rust owner 的语义不漂移。
- 每片通用门：`app replay` 100% / fallback 0%、`make test` 671 OK、stdout+effects 双证、回退字节等价。

## 五、接线前待拍板的开放决策（不阻塞本 ADR 翻案）

- **Open-1 provider 出参的**生产**供给拓扑**：**已拍板 = (b) Rust 实现 provider transport（zj 2026-12-02）**。由此对本 ADR §决策摘要 2① 及 ADR-0021 §决策摘要 3 做如下**字面修订**：provider 层分两段——**transport 段**（Ollama `/api/tags`·`/api/chat` 与 encoder `/api/embed` 的 HTTP 调用、词法语料装载与 fit 调用装配）**可由 Rust 实现，接线片完成后即为生产 owner**；**采样语义段**（模型输出之非确定性、temperature）仍**不做等价主张**，录制期 oracle 仍由 Python canned 注入承担（0021 §二 录制纪律原样不变）。「provider 本体永久不迁」自此收窄为「**采样等价与 oracle 角色**永久不迁」。
  拍板接受的配套代价（入册为约束）：① transport 进入生产证明面——须以 cassette / 本地 fake Ollama / 故障注入 case 钉住；② Python 侧两套代理姿势不一致（encoder no-proxy opener vs `routing.py:83/:105` 裸 `urlopen` 随 env 代理），Rust 统一姿势由 sB1b 设计票定并落文档；③ `degrade_reason` 现为 `str(urllib 错误)` 字节串，Rust transport 的错误字符串口径在 sB1b 验收前须定；④ HTTP 客户端为新增依赖，选型须守 R19「依赖最少」并与 `db.rs` current-thread runtime 相处。落档：方案 (a) Python 薄适配器（原推荐，优势为零改判）与 (c) 递延**被否**。
- **Open-2 Web capture 写入口**：(i) 豁免留痕（web=transport 壳，Python 执行体由 `make test` 守卫）/ (ii) web 改经 Rust 前门 / (iii) 写入口收敛 MCP、web 保读面。
- **Open-3 补录面清单**：§决策摘要 4 所列分支，逐片接线前的最低录制覆盖面与是否引入 fuzz 对照，随各 sB 片开票时定。

## 六、批准后连带动作（拍板接受后执行）

**（2026-12-02 执行记录：第 1–4 项已随批准落地；第 5 项按口径未动。）**

1. 本 ADR 状态 proposed→已接受（记 zj 拍板日期）。
2. ADR-0018：头部加「局部更新（ADR-0022）」blockquote；§一「工具编码」行现行处置改为「胶合层 Destination 已翻 Rust、接线待 0022 §四」；§决策摘要 4 括注「切片 sA1–sA3 尚未开工」系过时陈述，更正为「三片已收口」。
3. ADR-0021：§三 末行与 §五「尚未发生」处回链「已经 ADR-0022 正式翻案（2026-12-__）」。
4. `ta-data-storage.md` §79 与 `ta-data-flow.md` §21：「未翻 Destination / 条件已具备（尚未发生）」→「owner 已翻 Rust（ADR-0022），生产接线待逐片门」。
5. `docs/README.md` Decisions 索引历史上未收录 0019–0021；0022 收录与是否补录属文档治理口径，本 ADR 不擅自改。

## 七、诚实边界（本 ADR 不冒充的事）

- 本 ADR **定 Destination，不代表生产已接线**：sB1–sB3 均未开工；「代码能力 ≠ 生产接线」caveat（0018 §三）不变——现网 capture/query 实际语义仍由 Python 链与近似前门承担。
- 不主张「Rust 与 Python 对真模型输入等价」——该命题无定义（0021 §五原样继承）；等价主张仅覆盖「给定同一 provider 输出的胶合层」。
- 前门 `zkc_query` 现状与 Python 全量 search 的语义差异（§四 sB1）在本文档时点**未被任何 case 钉住为等价**——它是已记录的前门缺口，本 ADR 不假装三片证据覆盖了它。
- provider 层、Web transport 壳、`size`/迁移执行器等 benefit-gated 部件的归属判定均不变。
- 若 zj 拍板不翻（维持 0018 原口径），本 ADR 作废留档，三片证据仍以 0021 §三 ✅ 口径存世，不产生任何代码动作。

## 验证证据（决策时点）

- `rust-anything app replay`：**234/234、fallback 0%**（sA3 收口时点实跑，含 231 基线非扰动复证）；`make test PY=.venv-zkc/bin/python`：**671 OK**；kill-switch 与 DSN-missing 双退路 stdout+effects 字节等价。
- 三片提交：`cb8b11b`（sA1）、`079b4fe`（sA2）、`2e5e0d6`（sA3）。
- 前门现状读码：`mcp_stdio.rs:287-294`（zkc_query 单路近似）、`:309-331`（capture not-ported）；Python 对照 `handlers.py:68-95`、`web/app.py:20/:103`。
- 本 ADR 为 doc-only，未改源码。
