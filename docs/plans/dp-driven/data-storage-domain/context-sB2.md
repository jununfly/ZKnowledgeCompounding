# sB2 · `zkc_capture` success-path 接线（撤 not-ported）+ routing env-proxy 同治

ADR-0022 §四 sB2 工单载体（task 4 / ticket 21–24）。三项拍板（zj 2026-12-02）：
**D1 投影契约 / D2 不发 audit / D3 词法 fit 全量移植**。

## 现状（开工时）
- `rust/app/src/mcp_stdio.rs` zkc_capture 臂仅复刻 pre-ingest 校验，成功路显式报
  `ingest path not ported (uuid4/now/Ollama — Q5 write boundary)`。
- 生产链可复用件：`routing_domain::run_merge`（sA2）、`ingest_domain` node INSERT + VAGUE enqueue
  SQL（sA3）、`encoder_transport::parse_http_url` + 手写 HTTP/1.1 骨架（sB1b）。
- 缺口面（本票新实现）：`/api/tags` health、`/api/chat` transport + decision 抽取、
  `LexicalRouter` fit/gate 校准 Rust 全量、capture 编排 + 响应体镜像、oracle harness、
  fake-Ollama chat/health 面。
- env-proxy 隐患：`routing.py:84/:105` 裸 urlopen 随 env 代理（Clash 下 localhost 挂起）。

## 落地（ticket 21–23，2026-12-02）

### A · Python 生产修（ticket 21 ✅）
- `src/zkc/routing.py`：模块级 `_OPENER = build_opener(ProxyHandler({}))`（对齐 `encoder.py:30`），
  `health()`/`chat_json()` 改走 `_OPENER.open`。`llm.py` 的同源隐患**不在本票范围**，余留记账
  （见末节）。
- 防漂移测试 `tests/test_routing_no_proxy.py`（3 条）：poison `http_proxy`→死端口后
  `health()`/`chat_json()` 仍直连成功（真行为测试）+ 源码级锁（OllamaClient 不得回退裸 urlopen）。
  `make test` 671→**674 OK**。

### B · Rust capture 接线（ticket 22 ✅）
新单元（`rust/app/src/units/`）：
- `capture_transport.rs`：`/api/tags` 探活（`health_once`，失败→False，routing.py:80-87）+
  `/api/chat`（`chat_once`，format=json/temperature=0，失败→None=信号缺失，routing.py:89-113）；
  decision 抽取镜像 `re.search(r"\{.*\}", DOTALL)` 贪心语义（首个 `{`→末个 `}`）；
  SYSTEM_PROMPT 与 routing.py:44-52 逐字一致；同 sB1b 四决策（tokio::net 手写 HTTP/1.1、
  no-proxy 直连、注入 base_url、无 keep-alive）。
- `capture_lexical.rs`（**D3 全量移植** routing.py:169-300）：tokenize（与
  zkc-routing-tfidf-rs 原语同语义）+ idf（`log((n+1)/(c+1))+1`）+ 类质心（首次出现序）+
  gate corpus-derived 中点校准（不可分/单类回退 seed 0.5）+ min_examples_per_class=3 冷启动 +
  predict。**present 语义**：语料非空即 present=true（=生产 `lexical_router is not None`），
  欠拟合时 predict 恒 (None,0.0)→abstain-disagree，与 `build_routers`（routing.py:426-428）对齐。
  **浮点口径**：idf/质心保持插入序、cosine 公共 token 排序（先例 port::cosine）；公共 token≥3 时
  与 Python set 迭代序可能差末位 ulp，但 ulp 只进 gate 值（**从不穿 stdout 契约**）；录制语料
  设计为公共 token≤2 形态（见 `lexical-corpus-sb2.json`）。
- `capture_domain.rs`：单真相源 `run_capture`——injection 标记（injection-detection-rs port）→
  health→chat→词法→`routing_domain::run_merge` 复用→node INSERT（pg.py:112-137 insert 分支）→
  VAGUE ⇒ review_queue 'classify' enqueue→decay 0.0（新 node review_interval=None ⇒
  `compute_decay_score` 恒 0，**省略写 0 的 UPDATE**：不改变任何可观察列；记账项）。
  响应体字段序 == `capture.py:142-149` dict 插入序。
- 接线：`mcp_stdio.rs` capture 臂撤 not-ported（**生产响应体含真实 uuid**，valid_from=now 经
  `now_rfc3339()`）；`unit-capture` unit front-door（录制面输出经 `project()` 哑 uuid）；
  `cli.rs UNIT_COMMANDS` / `rust/app/rust-anything.json` / `mod.rs dispatch`（DSN 门控 =
  ingest-domain 形状）。

### 拍板落实
- **D1 投影契约**：随机值（gen_random_uuid）永不穿 stdout——`unit-capture` 与 oracle harness
  两侧统一把 `items[].node_id` 哑成 `"<uuid>"`；生产 MCP 响应体保持真实 uuid（投影只属录制面）。
  新 node 行 title 带 `@@ingest@@` sentinel（dump.sh 谓词排除，sA3 先例）→ effects 基线不变。
- **D2 不发 audit**：capture.py:113-133 的 `injection_attempt_detected`/`capture_ingested`
  事件 Rust 前门与 oracle harness 均**不发**（协议面无差异）；记 ADR-0022 §七有意分歧。
- **D3 全量移植**：见 capture_lexical.rs。

### 退路（0019 §四4 同款，双保险实测）
1. unit kill switch：`RUST_ANYTHING_UNIT_CAPTURE=original` → harness_fallback
   `scripts/zkc_capture.py`（kebab flags 1:1；harness 接 `--valid-from` 透传后丢弃——只影响
   DB 列不穿契约）。**实测 stdout 与 harness 直跑逐字节等价、stderr 0 字节**。
2. MCP 前门：`RUST_ANYTHING_MCP_CAPTURE=off|original|0` → 恢复 not-ported 拒绝文案
   （`CAPTURE_NOT_PORTED_LITERAL`，逐字保留）。**实测 MCP frame 文案一致**（sB1 encoder-off 同风格）。

### C · 录制（ticket 23 ✅）
- oracle harness `scripts/zkc_capture.py`：驱动生产 `capture_documents`（真实 transport +
  真实 LexicalRouter fit），audit_sink=None（D2），输出投影 JSON indent=2。
- `fake_ollama.py` 增 `GET /api/tags`（恒 200）与 `POST /api/chat`（`--chat-track/--chat-conf`
  canned decision；缺省 404=信号缺失面）。
- 新 app-case 5 套：
  - `unit-capture-commit-static`：fake@55440 static@0.9 + sb2 语料 → doc-a dual-agree static /
    doc-b abstain-disagree+注入留痕（injection_markers/untrusted_items 面）。
  - `unit-capture-commit-dynamic`：fake@55441 dynamic@0.8 无语料 → llm-only dynamic。
  - `unit-capture-vague-enqueue`：fake@55442 vague@0.4 无语料 → abstain-llm → enqueue classify
    （review_queue 不入 dump，靠 reason 语义留证）。
  - 缺口面补录：`unit-routing-domain-abstain-disagree` / `unit-routing-domain-llm-only`
    （sA2 时点欠账的两分支）。
- 三案 stdout **rust==oracle 逐字节**；`fs.sandbox` 下语料路径须**绝对路径**（相对路径被
  沙箱 cwd 限制，已踩坑记此）。

## 门实跑（2026-12-02）
- `cargo build` 0 警告；`cargo test` **15/15**（lexical fit/gate/冷启动 6 + transport decision/
  死 Ollama 3 + encoder 既有 6）。
- `rust-anything app replay --build rust/app/target/debug/metrics-snapshot`：**250/250、
  fallback 0%**（245 基线 + 本票 5）。既有 245 case 无回归。
- `make test PY=.venv-zkc/bin/python`：**674 tests OK**（671 + no-proxy 3）。
- **replay 依赖（在 4 fake 基础上 +3）**：encoder 系 `55434 --dim 768`、`55435 --dim 512`、
  `55436 --dim 768 --count 2`、`55438 --dim 768 --lead 1.0`（55437 空）；sB2 系
  `55440 --chat-track static --chat-conf 0.9`、`55441 --chat-track dynamic --chat-conf 0.8`、
  `55442 --chat-track vague --chat-conf 0.4`。
- **坑**：`rust-anything.json` 的 db_reset 是裸 `python3 rust/metric-app/seed.py`——须
  `PATH=.venv-zkc/bin:$PATH` 前置跑 replay，否则 psycopg 缺失静默失败、seed 不清库。

## 对账（ticket 24）
ADR-0022 §四 sB2 ✅、§五 Open-2 维持未决（Web capture 入口 = sB3）、§七 caveat 翻正：
capture 面「代码能力 ≠ 生产接线」自本票起**解除**——`mcp_stdio zkc_capture` 生产执行体为
Rust A-path（含真实 Ollama transport + 词法 fit + node INSERT + enqueue）。

## 余留（有意不在本票）
1. `src/zkc/llm.py:64/:73` 裸 urlopen 同源 env-proxy 隐患（faithfulness judge 面）——同治候选，
   另开小票。
2. 多 doc 混入空 title：生产 capture.py 循环内惰性校验（前几条已入库后报错），Rust 前门沿用
   既有全量预校验（零写入拒绝）——错误路径有意分歧，成功路径不受影响。
3. decay 初始化 UPDATE（写 0 值）省略：不改变任何可观察列；若未来 decay 模型对非静态轨
   非 0 初始化，此处须同步翻正。
4. `zkc_capture` 响应体跨语言逐字节等价结构性不可得（真实 uuid），由投影契约 + 字段序镜像 +
   `zkc_query` 读回路径兜住（D1 拍板记录）。

## code-review 修复（2026-12-02，review 后 commit 前处置）
1. **MAX_DOCS 双层重复** → 只留 `capture_domain::run_capture` 一份（mcp_stdio 前门删除重复块；
   Err 经 ValueError 包装得到同一字面），三 capture case replay 复证字节不变。
2. **routing 参数硬编码** → `route_doc` 的 `llm_gate`/`require_dual` 改为读取：unit 入参 >
   env（`ZKC_ROUTING_LLM_CONF_GATE` / `ZKC_ROUTING_REQUIRE_DUAL_SIGNAL`）> tuning 默认镜像
   （`routing_domain.rs` DEFAULT_*）；oracle harness `zkc_capture.py` 增 `--llm-gate`/
   `--require-dual`（缺省走生产 `tuning.get`，require_dual 经 `tuning.set` 留痕覆写）——
   tuning 覆盖时两侧同源。默认值下三 case replay 字节不变（复证）。
3. **DoD「encoder 向量供给」延期如实对账** → ADR-0022 §四 sB2 段补记：capture 面暂不触发
   encoder 召回（`embedding NULL` 硬编码），该行为 Python capture 现网亦不存在、非等价回归，
   记独立后续子票随 sB3/Open-2 评估。
其余 review 项入余留（item 5–8 追加）：

## 余留（追加，review 后未处置）
5. **decay UPDATE 省略与 `version_seq` 分歧**：生产 `update_decay`（pg.py:345）同时
   `version_seq = version_seq+1` → 生产新 node `version_seq=2` vs Rust `1`——OCC 版本列
   可观察分歧，被 `@@ingest@@` effects 谓词掩盖；若该面进入契约须同步翻正。
6. **valid_from 时区**：`ingest.py:133` 生产 naive 本地 `datetime.now()`，Rust `now_rfc3339()`
   为 UTC——timestamptz 列存在时区偏差（录制面显式字面不受影响）。
7. **MCP stdio 帧级 capture case 未录**：三条 e2e case 走 `unit-capture capture` CLI 面 +
   D1 投影，生产 `zkc_capture` 前门臂（kill-switch 与未投影 uuid 响应）无 frame 级 replay 钉
   （sB1a 有先例）；随 sB3 补。
8. **fake_ollama 启动横幅格式变更**（`chat={track}@{conf}`）与 `rust-anything.json` 尾换行
   丢失——横幅无金标消费方、尾换行噪音，commit 前顺手修（已修尾换行则忽略）。
