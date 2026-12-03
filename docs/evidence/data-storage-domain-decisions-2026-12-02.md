# Data Storage Domain 胶合层转 Rust（ADR-0021 sA1–sA3 / ADR-0022 sB1–sB3）· DP 逐字决策归档

> 来源：dp-driven 载体 `docs/plans/dp-driven/data-storage-domain/`（2026-12-02 closeout 后物理删除）。
> 一次性取证归档（evidence），不作 proof/产品语义来源；语义结论权威 =
> [ADR-0021](../zj-adr/0021-domain-recording-seam-design.md) +
> [ADR-0022](../zj-adr/0022-domain-glue-rust-destination.md) +
> `docs/architecture/ta-data-flow.md` / `ta-data-storage.md`。
> 姊妹篇：`data-storage-rust-decisions-2026-12-01.md`（写面 tk0–tk6）、
> `data-storage-rust-read-decisions-2026-12-01.md`（读面 rA1–rA5）。

## 载体概览（closeout 快照）

- destination: domain 胶合层逐片转 Rust owner（ADR-0021 sA1–sA3 → ADR-0022 sB1–sB3 接线）。
- 规模：tasks 6（全部已完成）· tickets 29 · findings 1 · edges 19（blocks 13 + parent/derived 6）。
- §9 metrics（calibration state = uncalibrated，阈值待首份实跑数据）：
  reflow_correctness **100%**（audit 30 项、violations 0）；orchestration_rounds 0；
  token 未录制；cohesion 无标注 plan；事件 7 = plan_terminal 6 + membership 1。
- 主链 commits：sA1 `cb8b11b` · sA2 `079b4fe` · sA3（3 case）· sB1a `e26b0d4` · sB1b `96aa84b` ·
  sB1c `51dbeed`/PR#9 · sB2 `7e06b8d` · sB3 `8814ab5`。
- 终局门：`app replay` **250/250、fallback 0%** · `make test` **684 OK**（skipped 3 = 环境门控 e2e）·
  cargo 15/15、0 警告。
- 完整 closeout 快照原件旁置留存（守 §5.2 closeout 后置条件）：
  [`data-storage-domain-process-summary-2026-12-02.md`](data-storage-domain-process-summary-2026-12-02.md)
  （tasks/blocks/derived/parent 全表）·
  [`data-storage-domain-metrics-2026-12-02.md`](data-storage-domain-metrics-2026-12-02.md)
  （§9 五指标 + 事件计数 + 图概览）。

## sA2 · routing 双信号 merge（CONTEXT.md）

- route_text 五分支逐行钉（`:317-318` health 自动降级 / `:332-345` 离线两路 / `:348-354`
  abstain-llm / `:358-372` dual-agree 与 abstain-disagree / `:374-380` llm-only）；
  RoutingResult 字段序即契约序（track, confidence, llm_track, llm_conf, lexical_track,
  lexical_conf, source, aborted）。
- provider 出参化九入参：decision/llm_available/client_healthy/llm_gate/lexical_present/
  lex_track/lex_conf/lex_gate/require_dual。
- 雷区定案：confidence 仅 select/min 浮点直传（整数须两侧统一 float 呈现）；
  `lexical_present` 与 `lex_track` **正交不可合并判据**；decision 非法 → (None,0.0) → abstain-llm。

## sA3 · ingest_with_routing 全链 + 写面缺口处置

- **随机 id 处置方案 A（Human 拍板）**：生产 `save()` 内部 commit 不可回滚（oracle 安全）⇒
  `dump.sh` node 查询加 **sentinel 排除谓词** `title NOT LIKE '@@ingest@@%'`，sA3/sB 系 case
  用前缀 title 造新行——既有 231 基线 effects 逐字节不变；方案 B（in-txn 回滚）否决（动生产）。
- stdout 组合投影（两侧同源）：RoutingResult 8 字段 + node 读回（无 id，含
  `embedding_present` bool）+ `classify_open_delta` 计数（不用 id 列表）。
- 雷区定案：`routing_confidence = llm_conf`（**非 confidence**，ingest.py:135）；VAGUE 判定只看
  `track=="unrouted"`（入队条件），reason=result.aborted（可能 None）；valid_from 固定字面防二次格式化。

## sB1a · zkc_query 等价接线（context-sB1.md）

- 读码定案（六条实证）：护栏在单元面前门成立、**真 MCP 线上不成立**（mcp_stdio 无拒绝分支 +
  transport 面零录制）——本片核心修复对象；Python audit sink 生产未接线 ⇒ `private_scope_denied`
  非线上可观察面，wire 合同 = deny 体本身；两侧现网等价面 = 结构化单路（encoder=None 整路跳过）。
- **输出形状非自由替换**：MCP item（node_id/evidence_refs/decay round-3、无 content）≠ merge hits
  （id/content/round-4）⇒ merge no-encoder 分支 + **MCP 投影层**（round-3 从原列再投影，
  防 double-rounding）。
- 参数三差异钉死：limit 默认 handler=20（包装层 `unwrap_or(20)`）；钳制 max(1) ✓；空 q 跳过 ILIKE ✓
  （顺带修正 legacy `run_mcp_query` 空 q 绑 `%%` 滤 NULL title 的缺陷）。删除 legacy，单真相源。
- 闸实录（2026-12-02）：replay 234→**237/237**、fallback 0%；kill-switch 3 新金标逐字节；
  transport 冒烟：无 DSN + private_claims → deny 体（修复前是 `ZKC_PG_DSN not set`）。

## sB1b · Open-1(b) encoder 召回首个载体（context-sB1b.md）

四项设计决策（zj 2026-12-02 拍板）：
1. **transport = 手写极简 HTTP/1.1 over `tokio::net::TcpStream`**（零新 crate，仅 tokio
   net/io-util/time feature，守 R19；否决 reqwest/ureq/裸 hyper）；只 POST `/api/embed`，
   不做 keep-alive。
2. **代理姿势 = 统一 no-proxy**（对齐 `encoder.py:30`；`routing.py:83/:105` env-proxy 隐患
   入册转记 sB2）。
3. **degrade 口径 = 混合口径**：条数不符/维度不符镜像 `encoder.py:67/:72` 模板字面（与 oracle
   逐字节等价）；网络/连接失败发**固定字面量** `embed 调用失败: transport error`（urllib 串环境
   相关不可钉，此路不主张等价）；降级只写 `degraded=true`，绝不抛。
4. **cassette = fake-Ollama + 故障注入**：4 金标 + sA1 缺口面（列/模型配对错 → 维度校验降级，
   不静默混用）；kill-switch 退路 = 「无 encoder 结构化单路」而非 Python 等价（现网无此行为）。

后续：sB1b-wire（opt-in 接线，既有 8 项 mcp-query 金标逐字节不变）→ sB1c（`encoder` 纳入
`zkc_query` 契约 schema，**口径 i**：本机 Ollama `/api/embed` = 同机 IPC、不算 egress，
`egress` 保持 `[]`）。

## sB2 · zkc_capture success path 撤 not-ported（context-sB2.md）

- `capture_domain::run_capture` 单真相源（mcp_stdio 生产面 + unit 录制面共函数）：
  injection → health/chat transport（no-proxy，失败折叠 False/None 绝不抛）→
  **LexicalRouter Rust 全量移植**（`capture_lexical.rs`：tokenize/idf/质心/gate corpus-derived
  中点校准/3 例冷启动）→ sA2 merge 复用 → sA3 INSERT/enqueue SQL 复用；响应体字段序 ==
  capture.py:142-149。
- 三项拍板：**D1 投影契约**（录制面 node_id→`"<uuid>"`，生产体真实 uuid；随机值永不穿 stdout）；
  **D2 不发 audit**（协议面无差异，有意分歧）；**D3 词法全量移植**。
- 门：replay 245→**250/250**、三主分支 e2e rust==oracle 逐字节、双退路实测
  （`RUST_ANYTHING_UNIT_CAPTURE=original` / `RUST_ANYTHING_MCP_CAPTURE=off`）。
- **DoD 延期如实入账**：「encoder 向量供给」本票未做（INSERT 硬编码 NULL）→ 转 ticket 并入 sB3
  （后于 ticket:28 完成）；`make test` 671→674（+3 routing poison-env 防漂移）。

## sB3 · Web capture 入口 Open-2 = 选项 (ii) 落地（context-sB3.md）

- **拍板**：D1 = (ii) web 改经 Rust 前门（否决 (i) 豁免留痕——caveat 不消除；(iii) 收敛 MCP——
  伤 web 快捕获 UX）；D2 = encoder 供给并入本票；D3 = parity 钉 Rust face，web 层不加 replay case。
- 接线：`rust_front_selected()` 选型（kill-switch `RUST_ANYTHING_WEB_CAPTURE` > 注入缝 > DSN >
  二进制存在性）→ subprocess `unit-capture capture --web_face` → adapter 投影回 web 摘要契约；
  `run_capture` 增 opt-in `web_face`（items 扩 RoutingResult 摘要 + `embedding_present`，
  默认面 parity 不变 ⇒ 既有金标零重录）。
- encoder 供给（ticket:28）：`encoder` 对象 opt-in（形状同 zkc_query，缺省 nomic/768/60s）→
  `embed_once` → INSERT 带 embedding；**Err → NULL 降级绝不抛**；主阀 `RUST_ANYTHING_MCP_ENCODER`；
  并纳入 `zkc_capture` 对外契约 schema（可选属性，required 不变，无 sha 闸、无金标含
  inputSchema → 单点改动）。
- **两个真 bug（e2e 假绿根因）**：① create_app `decision_router = decision_router or built_dr`
  遮蔽原参 → 选型把 built 路由误判注入缝 → web 从未走过 Rust（首证作废重证，修法：遮蔽前拍定）；
  ② unit face 契约 `<fn> <json-array>`，web 传裸 object 必败（修法：包数组）。
- **replay 面无诚实钉法（评估结论）**：默认面不暴露 embedding（parity）、web_face 带真实 uuid
  （D1 禁穿 stdout）→ 供给可观察面 = web_face 字段 + DB 读回，由 `make test-e2e-capture`
  （CI full job 同 target，+ rust toolchain step）三案钉住。
- 收口后 ADR-0022 §七「代码能力 ≠ 生产接线」caveat **全清**：query + capture 三写入口
  （MCP/Web/unit）单真相源翻 Rust；Web 壳本身维持 Python（Q2=C 口径不变）。

## 余留清单（有意出册，非缺口）

1. `llm.py:64/:73` 同源 env-proxy 隐患（capture 链不经过它，sB2 只同治 `routing.py`）。
2. 多 doc 混入空 title 的错误路径分歧：Rust 前门全量预校验（拒绝在先零写）vs Python 循环内
   惰性校验（前几条已入库）。
3. decay UPDATE 省略的 OCC 分歧：Rust 新行 `version_seq=1` vs 生产 `update_decay` +1 → `2`
   （被 `@@ingest@@` effects 排除掩盖）。
4. valid_from 时区：ingest.py 是 naive 本地 `datetime.now()` vs Rust `now_rfc3339()`（UTC）。
5. D2：Rust 前门不发 audit（有意分歧，协议面无差异）。
6. 生产 Rust 数据路径稳定 ≥30 天后再评估移除 kill-switch（0019 §四 D 项触发器条款适用，
   含本批 `WEB_CAPTURE`/`MCP_CAPTURE`/`MCP_ENCODER` 三阀）。
