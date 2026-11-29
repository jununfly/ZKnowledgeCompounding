# Ticket 9 收口结案证据（D3/D4/D5/D40：CLI/MCP/Web adapters 迁移）

日期：2026-11-29
结论：**ticket 9 关闭（已完成）**——可迁移/可定性的 adapter 工作已穷尽，剩余各有归属。
性质：过程态证据（`docs/plans/`），结案事实以本文件 + DP carrier 记录为准。

## 一、关闭判据

ticket 9（D3/D4/D5/D40「CLI/MCP/Web adapters 迁移」，task 3）原 hold「等待 Q2 与核心 piece」早已解除：
Q2=C（砍 Web）已定，核心 piece（ticket 8）已关闭，三个边界 ADR（0015/0016/0017）已由 zj 拍板。

「完成」在本票的口径 = **每个子 adapter 都有终局 disposition**，不是「全部 gated port 通过」。
依据 ADR-0015/0017：Storage-bound 域函数与 CLI 语法是**工具编码边界导致的永久留 Python**，
其 Rust 侧以「薄前门 + 委托 Python domain」形态满足，不再以「gate 通过」为完成判据。
这与 ticket 8「可证纯函数切片穷尽」的口径不同，勿混读。

## 二、8 个子 ticket 的 disposition

| 子票 | ref | 结论 | 依据 |
|---|---|---|---|
| 46 | mcp-exposure | 已完成（既有） | `exposure-slice-evidence.md` |
| 47 | cli-parser | **按 ADR-0017 定性收口** | CLI 语法=库/语法编码边界永久留 Python；clap 版 13/13 但 size 13.4x FAIL 无豁免；转编排壳口径 |
| 48 | capture-profile | 已完成（既有） | `capture-profile-slice-evidence.md` |
| 49 | web-review-domain | 已完成（既有） | `web-fastapi` 解耦 + domain 处置；Q2=C 无 Web Rust 对应 |
| 50 | mcp-handlers | **按 ADR-0015 定性收口** | search 域函数永久留 Python；Rust 编排壳 + 委托 Python domain，非 gated port |
| 51 | mcp-capture-docs | **按 ADR-0015 定性收口** | ingest/routing 域函数永久留 Python；同上 |
| 52 | mcp-wiring-door | **事实层完成（hold 文本过时）** | MCP stdio JSON-RPC 前门已由 `049bd89`/`be207f9`/`c33d28f`/`be5a1e1` 建成并验 byte parity；原 hold「前门未建」不再成立 |
| 53 | cli-dispatch-door | **按 ADR-0017 定性收口** | zkc 全 CLI dispatch 前门趋向 Python 壳口径；`rust/app` 只有 metrics-snapshot + 25 unit 命令前门，无独立 zkc CLI app record（工具层限制，非遗漏） |
| 54 | cli-clap-port | **按 ADR-0017 定性收口** | clap crate `rust/cli-clap-rs` 留实证勿 enable；size 结构性不可满足 |

47/50/51/53/54 五票的「已完成」= **disposition 闭环（ADR 定性 + 不再追 gated port）**，
不代表 gated equivalence port 通过，也不代表各票的编排壳实体均已建：
- 50/51 的 Rust 编排壳实体由 tk-52 的 mcp_stdio 前门承担（4 handler A-path + capture error parity）；
- 47/54/53 的「zkc 全 CLI 薄壳委托 Python parse_args」按 ADR-0017 留作前门另议，
  工具层无独立 zkc CLI app record 支撑，本收口不重复立票，也不冒充该壳已建。

52 是唯一「事实层有实体交付」的子票（MCP stdio 前门 406 行 + byte parity）。

## 三、MCP stdio 前门的实际达成边界（tk-52 交付）

`rust/app/src/mcp_stdio.rs`：newline-delimited JSON-RPC 循环，dispatch 覆盖：

- `initialize` / `notifications/*` / `tools/list` / `resources/list` / `resources/read` / error 路径：byte parity。
- 4 个 A-path handler（`zkc_query`/`zkc_review_queue_list`/`zkc_scheduler_due`/`zkc_review_queue_resolve`）：通过 sqlx 读侧 + `resolve_raw` 写侧，transcript byte-identical（含跨帧写可见）。
- `zkc_capture`：**仅 pre-ingest 确定性校验**（documents 必填/超 1000/空 title）4 帧 byte parity；
  success path 返回 `not-ported` ValueError——uuid4 Node id + `datetime.now()` + Ollama routing + DB 写
  属 Q5 写边界，按 ADR-0015 不 port、不做 parity 测试。
- 已知 determinism gap：`resources/read` 的 due 资源无 `as_of` 注入，走 wall-clock `now()`，
  c33d28f 已诚实标注为 inherent gap（除该时间戳外 byte-identical）。

## 四、诚实边界（本收口不冒充的事）

- ticket 9 关闭 ≠ adapters 全 gated port：多数子票是「永久留 Python + Rust 编排壳」，
  这是 ADR-0015/0017 的**实质收窄**——zj 已知悉并选择，非默认翻案。
- 关闭 ≠ capture 成功路径可用：Rust 侧 zkc_capture 只做 pre-ingest error parity，
  真实 ingest 仍走 Python（Q5 写边界）。
- 关闭 ≠ 生产 Python 下线：`src/zkc/**` 仍是生产实现；Rust 前门是 process-only 交付。
  「代码能力 ≠ 生产接线」caveat 不变。
- 未录边界（Unicode Nd、`\x1c-\x1f` isspace、PG real 精度等）已在各 finding 登记，不因收口隐没。
- 47/54 的 clap crate 留作实证勿 enable——不因 ticket 关闭而被误读为「可启用」。

## 五、机械验证快照（收口时点 2026-11-29 09:39）

| 检查 | 结果 |
|---|---|
| `rust-anything app replay . --build rust/app/target/debug/metrics-snapshot` | **199/199 passed，fallback 0.0%（0/199）** |
| `make test` | **671 tests OK** |
|  ticket 8 收口时基线 | smoke 123/123、replay 134/134（本票前门扩至 199 case） |

## 六、对 lift 链（ticket 11）的影响

ticket 11（app wire + app lift 纯 Rust 化）的 blocks 为 9 与 10，二者现已全部完成 → 派生阻塞清除。
但 lift 的真实判据须正视 ADR-0015/0017 的收窄：Destination 的「纯 Rust」对
search/ingest/routing/CLI 语法链已不可达，剩下的是「Rust 前门 + Python domain 委托」。
ticket 11 是否以此口径收口、或另开切片，属 zj 决策，本文件不代答。
