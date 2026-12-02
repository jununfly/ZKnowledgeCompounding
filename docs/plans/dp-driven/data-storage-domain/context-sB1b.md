# sB1b · MCP zkc_query 启用 encoder 召回（Open-1(b) 裁定首个载体 · 设计票收口）

ADR-0022 §五 Open-1 已拍板 = **(b) Rust 实现 provider transport**；本票 = sB1b 的四项设计决策（约束 ①②③④）。
sB1a（commit `e26b0d4`，237/237）已在 `search_domain.rs` merge 预留 `encoder_vector`/`encoder_fail` 入参位——
**sB1b 只供数据、不再动胶合**（见 `context-sB1.md` §41）。这是**新行为**，不以「对 Python 现网等价」验收
（该 embedding 召回行为 Python MCP 现网不存在，见 0022 §四 sB1b / §五）。

## 四项决策（zj 2026-12-02 拍板）

### ① transport 选型 = 手写极简 HTTP/1.1 over `tokio::net::TcpStream`（约束④ / R19）
- 现状：全仓无 HTTP client；Ollama 为 `http://localhost:11434` 明文、无 TLS；`db.rs:23` 用 tokio
  `new_current_thread`，app 已依赖 tokio（`macros`/`rt-multi-thread`）。
- 决策：仅给现有 tokio 增开 `net` + `io-util` feature，手写 HTTP/1.1 POST（已知小 JSON body/response），
  **零新增 crate**，async-native、与 current-thread runtime 相处、最守 R19「依赖最少」+ `test_r19_guard`。
- 否决：`reqwest`（拉 hyper/tower 一串，疑触依赖守卫）、`ureq`（阻塞式，需 spawn_blocking 适配 async）、
  裸 `hyper`（底层库仍须手写连接管理）。
- 边界：只 POST `/api/embed`，`Content-Type: application/json`；请求体 `{model,input:[text]}`、
  响应取 `embeddings`（`encoder.py:54-65` 同款）。不做 keep-alive/连接池（单次调用即弃）。

### ② 代理姿势 = 统一 no-proxy（约束②）
- 现状：`encoder.py:30` `_OPENER = build_opener(ProxyHandler({}))`（localhost 必须绕 Clash，否则无限挂起）；
  `routing.py:83/:105` 裸 `urlopen` 随 env 代理。
- 决策：Rust encoder transport **一律 no-proxy**（直连 base_url，绝不读 env `http_proxy`），对齐 encoder 姿势。
- 连带入册：`routing.py` 的 env-proxy 同源隐患（亦打 localhost Ollama，Clash 下会挂）**不在本票范围**，
  记为 sB2（capture/routing transport）待处理项。

### ③ degrade 口径 = 混合口径（约束③）
- 现状：`search.py:71` `degrade_reason = str(EncoderError)`；三类模板见 `encoder.py:64/67/72`：
  - 条数不符：`embed 返回条数不符: 期望 {N}，收到 {type}`
  - 维度不符：`embed 维度不符: 期望 {D}（{model}），收到 {got}`
  - 调用失败：`embed 调用失败: {urllib/os/value 错误}`
- 决策（可钉的钉、不可钉的规范化）：
  - **条数不符 / 维度不符**：Rust 镜像上述模板字面（纯 string format，无环境依赖，与 oracle 逐字节等价）。
  - **网络/连接失败**：urllib 错误文案环境相关、本就不可录制钉死 → Rust 发**固定字面量**
    `embed 调用失败: transport error`（终串名验收前定稿并落文档），不再试图复现 `<urlopen error …>`。
- 语义不变：降级只写 `degraded=true` + `degrade_reason`，**绝不抛异常**（承 sA1 降级不静默混用纪律）。

### ④ cassette 钉法 = fake-Ollama + 故障注入（约束①）
- 范式沿用 sA1/sA3：app-case `.toml` + stdout + `effects` 金标 + `RUST_ANYTHING_UNIT_*` kill-switch。
- 决策：传输单元 base_url 由入参注入（不硬编码 localhost），录 **4 金标 + 1 缺口面**：
  1. happy：fake-Ollama 返回 768 维 → embedding 候选入 merge、`degraded=false`。
  2. 维度不符：fake 返回错维向量 → 按③模板降级。
  3. 连接拒绝（故障注入）：→ ③固定字面量降级。
  4. 条数不符：→ ③模板降级。
  5. sA1 缺口面（0022 §四 sB1b「维度配对错降级」）：encoder 向量与 `column` 模型/维度配对错 → 维度校验失败降级（不静默混用）。
- kill-switch 退路 = 退回「无 encoder 结构化单路」（`encoder absent` 分支，`degraded` 恒 false），
  **而非 Python 等价**（该行为 Python MCP 现网不存在）。

## DoD（sB1b 实现票范围，随下推工单展开）
- `search_domain` 新增 async encoder transport（①），供 merge 的 `encoder_vector`/`encoder_fail`（不动胶合）。
- no-proxy 姿势落地（②）；`routing.py` 隐患入册交 sB2。
- 混合 degrade 口径三类字面定稿 + 录制钉住（③）。
- 4 金标 + 列配对错缺口过 `app replay`；kill-switch 退路验证（④）。
- 每片通用门（0022 §四）：`app replay` 100% / fallback 0%、`make test` 671 OK、stdout+effects 双证。

## 载体记账（本设计票处置）
- ticket:15 `sB1b-transport-design`（external_hold = 本四项）→ 拍板后清 hold、置已完成。
- 决策沉淀为 finding（本 md 为其 corpus）→ 派生 sB1b 实现票（transport / degrade / cassette / wire）。

## ✅ ticket:16 `sB1b-transport` 落地（2026-12-02）
实现 ①（tokio::net 手写 HTTP/1.1）+ ②（no-proxy）+ ③（混合口径，happy/条数/维度与 oracle 等价、网络发固定字面量）：
- `rust/app/src/units/encoder_transport.rs`（新，手写 glue）：`unit-encoder-transport embed` →
  `embed_once`（tokio::net 直连 base_url，Connection: close，读至 EOF，超时；非 http/连接失败/非 200 →
  `NETWORK_FAIL_LITERAL`）+ `parse_embed`（镜像 `encoder.py:65-73` 条数/维度模板）。产 merge 入参
  `encoder_vector`/`encoder_fail`（`search_domain::run_merge` 预留位），只供数据、不动胶合。
- `rust/app/Cargo.toml`：tokio 加 `net`/`io-util`/`time` feature（**零新 crate**，守 R19）。
- 接线：`cli.rs::UNIT_COMMANDS` + `mod.rs` dispatch 臂（`RUST_ANYTHING_UNIT_ENCODER_TRANSPORT=original`
  → `scripts/zkc_embed_transport.py` oracle）+ `rust-anything.json` 命令项。
- 测试件：`scripts/fake_ollama.py`（确定性 /api/embed，`v[i]=i*0.5` 768，二进制精确可表）；
  `scripts/zkc_embed_transport.py`（Python oracle，走生产 `encoder.encode_texts`）。
- 金标 `rust/app-cases/unit-encoder-transport-embed-768.{toml,stdout,stderr,effects}`。
- 门实跑：`cargo build` 0 警告；`cargo test` 5/5（happy/dim/count/连接拒绝/非 http）；
  `rust-anything app replay`（`--build rust/app/target/debug/metrics-snapshot`）**238/238、fallback 0%**；
  `make test PY=.venv-zkc/bin/python` **671 OK**；kill-switch Python oracle vs Rust A-path **stdout 逐字节等价**。
- **replay 依赖**：本 case 连 `http://127.0.0.1:55434`，回放前须 `python3 scripts/fake_ollama.py --port 55434 --dim 768`
  在跑（与既有 PG@55433 用例同类外部依赖）。
- 余下：ticket:17 `sB1b-degrade`（三类字面定稿 + 录）、ticket:18 `sB1b-cassette`（故障注入 + sA1 列配对错缺口）、
  ticket:19 `sB1b-wire`（merge 供数接线 + kill-switch 退无 encoder 单路），均已就绪（17/18 解阻塞、19 待 17+18）。

## ✅ ticket:17 `sB1b-degrade` + ticket:18 `sB1b-cassette` 落地（2026-12-02）

**三类降级字面定稿（③，`encoder_transport.rs::NETWORK_FAIL_LITERAL` + `parse_embed`）**：
1. 条数不符（含 embeddings 缺失/非数组/长度≠input）：`embed 返回条数不符: 期望 {count}，收到 {py_type}`
   —— 镜像 `encoder.py:67`；happy 输入 count=1；缺失 → `<class 'NoneType'>`、非数组 → 对应 Python type 名。
2. 维度不符（向量长度≠expected_dim，或列/模型配对错）：`embed 维度不符: 期望 {dim}（{model}），收到 {got}`
   —— 镜像 `encoder.py:72`；`got` = 实收长度（非数组为 `None`）。
3. 网络/连接失败 / 超时 / 非 http / 非 200：Rust 发**固定字面量** `embed 调用失败: transport error`
   （③ 明确：urllib 错误串环境相关、本就不可录制钉死；Python oracle 透传 `str(EncoderError)`，此路**不主张字节等价**）。

**新增 app-case 金标 4 套**（`rust/app-cases/unit-encoder-transport-{dim-mismatch,count-mismatch,dim-pairing,conn-refused}.*`）：
- `dim-mismatch`（17）：fake@55435 返 512、embed 期望 768 → `embed 维度不符: 期望 768（nomic-embed-text），收到 512`，**rust==oracle 字节等价**。
- `count-mismatch`（17）：fake@55436 `--count 2` 返 2 条 → `embed 返回条数不符: 期望 1，收到 <class 'list'>`，**rust==oracle**。
- `dim-pairing`（18，sA1 缺口）：fake@55434 返 768、embed 期望 4096（qwen3 列配对错）→ `embed 维度不符: 期望 4096（qwen3-embedding），收到 768`，**rust==oracle**（不静默混用，钉 ADR §四 sB1b「维度配对错降级」）。
- `conn-refused`（18，故障注入）：base_url@55437 无监听 → `embed 调用失败: transport error`，**Rust-only**（oracle 出 `<urlopen error [Errno 61] Connection refused>`，为 ③ 记录的有意分歧）。

**`scripts/fake_ollama.py` 增 `--count`**：强制返回 N 条 embeddings（条数不符故障注入），其余确定性不变。
**cargo 测试**：`column_pairing_mismatch_degrades` 显式锁列配对错语义（共 6/6）。

**门实跑**：`cargo build` 0 警告；`cargo test` **6/6**；`rust-anything app replay`（`--build …/metrics-snapshot`）
**242/242、fallback 0%**；`make test` **671 OK**；dim-mismatch/count-mismatch/dim-pairing 三降级串 rust↔Python oracle **逐字节等价**。

**replay 依赖（更新）**：encoder 系列 case 需 3 个 fake：
`fake_ollama.py --port 55434 --dim 768`、`--port 55435 --dim 512`、`--port 55436 --dim 768 --count 2`（55437 故意空 → 连接拒绝）。

**剩余**：ticket:19 `sB1b-wire` —— merge 供数接线（把 `mcp_query` 经此 transport 产 `encoder_vector`/`encoder_fail` 注入 merge 的 embedding 分支）+ kill-switch 退「无 encoder 结构化单路」；现已解阻塞、就绪。

## ✅ ticket:19 `sB1b-wire` 落地（2026-12-02）· sB1 全链完成
`search_domain::mcp_query` 接入 Open-1(b) transport：
- **opt-in 接线**：仅当 MCP 入参含 `encoder` 对象才走 transport（`embed_once`）→ 产 `encoder_vector`/`encoder_fail` 喂 `run_merge` 的 embedding 分支（**只供数据、不动胶合**，context-sB1.md §41）。无 `encoder` 键 ⇒ 走 sB1a 原路径 ⇒ **既有 8 项 `unit-mcp-query-*` 金标逐字节不变**（§四 sB1a 不变量守住，replay 实证无回归）。
- **kill-switch 退路（决策④）**：`RUST_ANYTHING_MCP_ENCODER=off|original|0` 时，即便带 `encoder` 参数也退「无 encoder 结构化单路」（`degraded=false`）。实测 encoder-off 输出与纯 no-encoder 查询 **逐字节等价**。
- **降级传播**：transport 失败 → `run_merge` `degraded=true` → MCP 信封 `degraded=true`（MCP 契约只出 `degraded` 布尔、不出 `degrade_reason`，与 Python handler `result["degraded"]` 一致）。

**新增 app-case 金标 3 套**（`rust/app-cases/unit-mcp-query-{embed-happy,embed-degraded,encoder-off}.*`）：
- `embed-happy`：`query="body 4"` + encoder(fake@55438 `--lead 1.0` 即 `[1,1,0…]`=node1 向量, k=3) → items = seed-4(structured) + seed-1/seed-2(embedding 召回)，`degraded=false`、count=3（复现 sA1 merge-both 候选）。
- `embed-degraded`：encoder base_url 死端口 → structured-only seed-4、`degraded=true`（③ degrade 经 MCP 面透传）。
- `encoder-off`：带 `encoder` 但 `RUST_ANYTHING_MCP_ENCODER=off` → structured-only seed-4、`degraded=false`（④ 退路）。
- `scripts/fake_ollama.py` 增 `--lead`（产 `[lead,1.0,0…]`，对齐 seed `vec()` 复现 merge 候选）。

**门实跑**：`cargo build` 0 警告；`cargo test` 6/6；`rust-anything app replay` **245/245、fallback 0%**（既有 8 项无回归 + embed 系列 5 + mcp-query embed 3）；`make test` **671 OK**；encoder-off == 无 encoder 结构化单路 **字节等价**。
**注**：生产 `mcp_stdio` 走同一 `mcp_query`（单真相源）；把 `encoder` 纳入 zkc_query 的 MCP tool schema 暴露面属后续 transport 壳改动（opt-in，未暴露前现网行为不变）。

**replay 依赖（最终）**：encoder 系列金标回放前须起 4 个 fake：
`55434 --dim 768`、`55435 --dim 512`、`55436 --dim 768 --count 2`、`55438 --dim 768 --lead 1.0`（55437 故意空 → 连接拒绝/降级）。

## 🏁 sB1（task 3）收口
ticket:15/16/17/18/19 全 已完成、无开放 ticket、pool 空 → `task status 3 --set 已完成`。
`complete-check` = **is_complete: true**（plans 0/1/2/3 全已完成）、`validate` ok、claims 空。
sB1a 等价接线（`e26b0d4`）+ sB1b encoder 召回（本批 16–19）合取 = ADR-0022 §四 sB1 达成。
后续 sB2（zkc_capture success-path 撤 not-ported）/ sB3（Web capture 入口 Open-2）另开票。
