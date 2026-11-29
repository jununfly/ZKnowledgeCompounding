> ## ⛔ EXPIRED · 不再维护（2026-11-29）
>
> 本 ADR 已由 zj 决议退役，从 `docs/zj-adr/` 迁入 `docs/durable/`，**不再维护、不得作为现行决策依据**。
> 其技术定性（边界类型、可证性、失败模式）已被 ADR-0018 整体继承并重新表述；现行权威一律以
> `docs/zj-adr/0018-*.md` 为准。本文件仅作历史溯源，保留原文不涂改。
> 对其他编号 ADR 的引用仅为当时的历史指针，**不构成现行引用链**。

# ADR-0015 · Storage-bound adapters 落定：search/ingest/routing 域函数永久留 Python，MCP adapters 降级为编排壳

日期：2026-11-28
状态：已接受（zj 拍板，finding:27 决议 = 选项 C）
关联：`docs/plans/dp-driven/rust-migration/finding-storage-bound-adapters.md`（finding:27 定性载体）、
`decisions.md` Q5 段、`0014-q5-metrics-boundary-final.md`（同族先例）、
`finding-web-fastapi-import-coupling.md`（finding:26，clap 缝姊妹边界）、
ticket 50（mcp-handlers）、ticket 51（mcp-capture-docs）、ticket 52（mcp-wiring-door）。

## 背景

ZKC → Rust 迁移中，task 2（核心 domain/repository）以标量/纯函数切片交付，
repository backend（psycopg→sqlx）已 port。但 MCP 五个 tool handler（task 3）编排的是
**组合 Storage 句柄 + 域对象的上层域函数**，而非可脱离 `Storage` 的纯计算：

- `zkc_query` → `zkc.search.search(store, ...)` + `store.claims.list_by_evidence(...)`（search 链）
- `zkc_capture` → `zkc.mcp.capture.capture_documents(store, decision_router, lexical_router, ...)`
  （ingest 链，内部驱动 LLM/Ollama 分流）
- MCP `wiring.py` → `zkc.routing.build_routers()`（routing 编排）

carrier 现状暴露矛盾：task 2 ticket 全 `已完成`，但 tk-50/51 仍挂 `external_hold`，
理由「search/ingest/routing 域函数未 port」。二者不能同时为真。结论：这批函数不在
task-2 纯函数切片范围内，属「工具编码边界」，与 Q5/ADR-0014 同构——**非业务不可迁，
是工具无法机械对照**。

## 决议（zj 2026-11-28，选项 C）

1. **search / ingest / routing 这批 Storage-bound 域函数永久留 Python**。
   定性为**工具编码边界导致的永久留置**，与 ADR-0014 其余 7 个 `MetricInputs`/dataclass
   函数同判。依据：
   - unit bridge 的 `_enc` 不能编码 `Storage` 句柄与其返回的域对象（Node/Claim/routing 结果），
     脱离 Python oracle 后 diff/gate 失去机械对照，退回自证；
   - 改签名脱 `Storage` 违反 Q3 修正（录制期 Python 原实现为唯一 oracle），同 Q5-B 已排除；
   - `search`/`routing` 进一步依赖 LLM/Ollama callable 缝（q5 类），非确定性可录 port。
2. **tk-50 / tk-51 降级为「Rust 编排壳」，不作为 gated equivalence port**。
   其 Rust 侧至多是薄 stdio 前门 + 委托 Python domain，完成判据不再是「gate 通过」而是
   「进程壳迁移 + 委托语义正确」；不再以「底层待 port」作悬置理由。
3. **finding:27 处置为「已完成」**：边界定性已做出，观察记录闭环。

## 后果

- 正面：task 3 的「Storage 未 port」悬置解除——tk-50/51 是**已定性的永久留置**，不是遗漏；
  frontier 真正可推进项收敛为 clap 版 port（见 finding:26，待 zj 立票）与 MCP stdio 前门
  （tk-52，依赖 rust-anything 工具链）。
- **代价（须正视）：缩小「纯 Rust 收口」范围**。Destination 的「`app replay` 100% / 纯 Rust」
  对 search/ingest/routing 这条链，将以「Python domain + Rust 编排壳」形态满足，而非全 Rust。
  这是对 Destination 的实质收窄，非默认，zj 已知悉并选择。
- 边界不变式：本 ADR 不改变「录制期 Python 原实现为唯一 oracle」；tk-52 的 MCP 前门若走
  进程壳迁移，同样受 Q3 约束（Python domain 真跑，Rust 壳仅转发，不自证）；这批函数任何
  后续重提须新 ADR，不得默认翻案（同 ADR-0014 处置 3）。
- 姊妹边界一致：tk-47（argparse→clap）= finding:26；tk-50/51（Storage-bound）= 本 ADR。
  二者同为「工具编码边界」，分别挂 task 3 各自 ticket 的 `external_hold`。

## 时点更新（2026-11-29，ticket 9 收口后）

> 本节只同步 ticket 9 收口后的事实进度，**不涂改上方决策正文、不翻案**。

- 上方「frontier 真正可推进项收敛为 clap 版 port（见 finding:26，待 zj 立票）与 MCP stdio
  前门（tk-52，依赖 rust-anything 工具链）」为 2026-11-28 的时点陈述，现已过时：
  - **clap 版 port**：已由 ADR-0017（zj 选 B）定性为库/语法边界、永久留 Python，
    不再是「待立票的可推进项」；`rust/cli-clap-rs` 仅留实证、勿 enable。
  - **tk-52 MCP stdio 前门**：已建成（`rust/app/src/mcp_stdio.rs`，4 个提交，byte parity），
    ticket 9（adapters）于 2026-11-29 收口，含本 ADR 涉及的 tk-50/51/52。
- 本 ADR 的**决策本体（Storage-bound 域函数永久留 Python + 编排壳口径）不变**；
  变化的是「哪些票还挂着」——6 个子票已全部终态，收口口径见
  `docs/plans/dp-driven/rust-migration/ticket9-closure-evidence.md`（过程态、非权威 proof）。
- 残留指向 ticket 11：其「纯 Rust 化」判据与本 ADR 及 ADR-0017 冲突，
  hold 已改写为「目标判据冲突待 zj 重定义」，收口判据须 zj 拍板。
