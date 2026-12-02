# sB1 · zkc_query 接线（sB1a 等价接线 / sB1b 启用 encoder 召回）

ADR-0022 §四（2026-12-02 拆票拍板）。Open-1 已拍板 = **(b) Rust 实现 provider transport**（字面修订见 0022 §五）——但 **sB1a 不依赖任何 provider**：两侧现状均为结构化单路，本片只收敛既有事实 + 修传输面缺口。

## 读码定案（本片设计的全部实证）

1. **Rust 侧存在两条 zkc_query 路径**（本会话读码）：
   - 单元录制路径：`unit-mcp-query` → `search_sql::run("query")`——**有** private_claims 拒绝（deny 体先于 DSN，`search_sql.rs:395-407`），6 金标含拒绝 case（query-5.golden = denied 体）。
   - 生产 transport 路径：`mcp_stdio.rs:287-294` → 直接 `run_mcp_query`——**无拒绝分支**（scope 只回显）；且 `app-cases` 对 mcp-stdio 传输面**零录制覆盖**（无 toml 引用 mcp-stdio）。即：护栏在单元面前门成立，在真 MCP 线上不成立——sB1a 的核心修复对象。
2. **Python 对照**：`handlers.py:69-73` 拒绝先于 `store_provider()`（不触库）；**audit sink 生产未接线**（`transport/__main__.py`/`mcp/__init__.py` 无 audit_sink 实参，`_emit(None)` no-op，handlers.py:27-33）——`private_scope_denied` 埋点**非线上可观察面**，wire 合同 = deny 体本身（0022 §四 sB1a 措辞据此收窄）。
3. **两侧现状等价面**：`handlers.py:79` 不注入 encoder → `search.py:63` encoder=None 整路跳过（非降级）→ `degraded` 恒 false；Rust 前门同落点。故 sB1a 接线 = 结构化面，无 provider 依赖。
4. **输出形状不是自由替换**：`unit-search-domain::merge` 的 hits（`id/content/created_at/sim/decay round-4`）≠ MCP item 形状（`node_id/evidence_refs/decay round-3`，无 content——隐私面）。直接换调用破金标。设计：MCP 面 = **merge 的 no-encoder 分支产 hits（语义权威：过滤/排序/limit 钳制/空 q 跳过 ILIKE）+ MCP 投影层**（decay round-3 与 refs 从**原列**再投影，绝不从 hits 的 round-4 渲染值二次舍入——double-rounding 雷区）。
5. **参数映射三处事实差异**（接线时须逐条钉）：
   - `limit` 默认：handler=20（`handlers.py:79`），`run_query` 默认=50（pg.py 签名）——MCP 包装层显式补 `unwrap_or(20)`。
   - `limit` 钳制：pg.py `max(1, int(limit))`（`pg.py:232`）≡ `run_query` `.max(1)` ✓。
   - 空串 q：pg.py `if q:` 跳过 ILIKE ≡ `run_query` `filter(!is_empty)` ✓（legacy `run_mcp_query` 反例：空 q 绑 `%%` 会把 NULL title 行滤掉——接线顺带修正）。
6. **键序**：serde Map 实为保序（金标 node_id 起首非字母序，234/234 佐证）；新投影沿用 legacy 插入序 `node_id,title,track,decay_score,source,evidence_refs` 与信封序 `items,count,scope,degraded,privacy`。refs 子查询原样复用 legacy SQL 文本（`recorded-literal`）。

## 实施面

- `search_domain.rs`：新增 `mcp_query_denial(&Value)->Option<Value>`（deny 字面迁址，`recorded-literal: handlers.py`）+ `async mcp_query(dsn,&Value)->Result<Value,String>`（merge no-encoder + 投影 + 信封）。
- `search_sql.rs`：`run()` 的 query 臂改用上述两函数；**删除 legacy `run_mcp_query`**（单真相源，不留旁路 SQL）。
- `mcp_stdio.rs`：`call_tool` 在 DSN 闸前加 zkc_query 拒绝早退（对齐 handlers 顺序）；match 臂改 `block_on(search_domain::mcp_query(..))`。
- `mod.rs`：`unit-mcp-query` 臂按 node-save 范式补**真退路**——`RUST_ANYTHING_UNIT_MCP_QUERY=original` 或 DSN-missing → `harness_fallback("scripts/zkc_query.py","query",..)`。
- `scripts/zkc_query.py`：加 `--mode`（默认/仅接受 `query`）以适配 harness_fallback 的 `--mode` 协议；flag 映射与既有键 1:1（query/limit/scope）。
- 金标：既有 6 项逐字节不变（回放开绿即证）；新增 3 项——`query-6`（缺省 limit→20 钉默认值）、`query-7`（空 q 全表钉 ILIKE 跳过）、`query-8`（limit=0 钉 max(1) 钳制）。手造范式同 sA3：seed → harness stdout + 只读查询 effects == 净种子 dump。

## DoD（= ADR-0022 §四 sB1a 本票范围）

`app replay` 234→237/237、fallback 0%；`make test` 671 OK；`RUST_ANYTHING_UNIT_MCP_QUERY=original` 回退与 golden 字节等价（stdout+effects）；`cargo test` 绿；`make mcp-gate` 不受扰。transport 面（mcp_stdio）无 app-case 形态——其查询体与单元路径**共函数**（`mcp_query`/`mcp_query_denial`），录制覆盖由单元金标结构传导；差异仅剩序列化（unit=pretty / transport=py_json 紧凑，均为既有范式）。

## 闸实跑记录（2026-12-02 收口）

- `app replay`：**237/237、fallback 0%**（既有 6 项 unit-mcp-query 金标含 query-5 deny，经新共函数路径逐字节复现——接线零扰动即 sB1a 等价主证）。
- kill switch `RUST_ANYTHING_UNIT_MCP_QUERY=original`（DSN 在场）：3 新金标 stdout 逐字节 == golden。DSN-missing 亦路由 harness——但其时 harness 无 recording-DSN 会连默认库，**不以 golden 等价为验收**（生产无 PG 场景，路由正确即可）。
- `make test` 671 OK；`make mcp-gate` 6 OK；`cargo build` 0 警告；`cargo test` 无失败。
- transport 冒烟（app-cases 覆盖不到的面，实证补位）：无 DSN + `scope=private_claims` → deny 体（修复前为 `ZKC_PG_DSN not set` 错误——本次核心缺口）；净种子 + public → 线体 == query-2 golden，且紧凑序列化逐字节 == Python `json.dumps` 默认。

## sB1b 边界（另票，external-hold）

(b) 裁定的首个载体：Ollama `/api/embed` Rust transport（768/nomic）+ MCP query 启用 embedding 召回 + dim-mismatch/降级字符串口径 + 代理姿势统一决定 + cassette/fake-Ollama 钉法。sB1a 的 `mcp_query` 已为其预留入参位（merge 的 `encoder_vector`/`encoder_fail` 键），接线时只供数据、不再动胶合。
