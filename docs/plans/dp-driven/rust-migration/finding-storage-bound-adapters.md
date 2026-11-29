# Finding · Storage-bound adapters 函数的处置口径（47/50/51 hold 的真因）

状态：未完成（待 zj 定性，与 Q5/ADR-0014 同类）。task 3 认领方 `zj-qwenwork-agent`
拆 adapter 编排时暴露的边界事实。本 finding 归属 task 2（核心 domain/repository），
因为它记录的是 task-2 纯函数切片**未覆盖**的那部分域函数。

## 矛盾（本轮触发本 finding 的问题）

carrier 现状：task 2（核心 domain 与 repository 迁移）的 ticket 已全部 `已完成`；
但 task 3 的三条 adapter 编排 ticket 仍挂 `external_hold`，理由是「Storage 域函数未 port」：

- tk-47 `cli-parser`：argparse→clap 缝（库编码边界，见 finding 另议）；
- tk-50 `mcp-handlers`：hold 写「mcp-handlers 编排绑 Storage（search/ingest 域函数未 port）+ callable（q5 类缝）」；
- tk-51 `mcp-capture-docs`：hold 写「绑 Storage/callable（ingest/routing 全函数未 port）+ 需 MCP 前门」。

二者不能同时为真。结论：**这些 Storage-bound 函数不在 task-2 的标量/纯函数切片范围内**，
它们吃 `Storage`（仓储句柄），与 Q5 的 `metrics_report(store)` 同构——
是「工具编码边界」导致的暂留，而非 task 2 已交付、也非业务不可迁。

## 与既有定性的关系

- Q5 / ADR-0014 已为 `metrics.py` 的 8 个 Storage/dataclass 函数定过口径：纯标量层先迁
  （`compounding_factor` gate 243/243），真吃 Storage 的走 A 路径（`app record --effects`）或
  永久留置。**本 finding 是同一边界在 search/ingest/routing 域函数上的延续**，不重复其结论。
- `finding-adapter-web-coupling.md`（已落定）把 `web/review.py` 的 3 个 review 函数 +
  `build_routers` 定性为 domain 并热插到 task 2；其 tk-49 现受 **rust-anything 工具链缺失**
  阻塞（沙箱与宿主均无该工具），与本 finding 是两个独立 gate。

## 待 zj 定性的处置选项（不代答）

对本 finding 覆盖的 Storage-bound adapters 函数（search / ingest / routing 编排入口），三选一：

- **A**：等 `app record --effects / --db-dump` 基建就绪后，对这些函数逐个走黑盒录制迁移
  （同 Q5 中 `metrics_report(store)` 的处置）。代价：中间输入组合 case 密度低于 unit-level。
- **B**：Rust 侧改显式结构体参数脱离 `Storage` 签名。排除——与 Q3 修正冲突（失去 Python
  oracle 机械对照，退回自证）。
- **C**：定性为「工具编码边界永久留置」（同 ADR-0014 其余 7 函数），写进 ADR，tk-50/51 的
  Storage 依赖随之关闭或降级为「Python 侧长期承载，Rust 仅编排壳」。

## 平行 gate

- rust-anything 工具链可用性是 adapter 编排的硬前置，无论本 finding 选哪条都需先解决。

## 落定（2026-11-28，zj 拍板 = C）

zj 选 **C**：search / ingest / routing 这批 Storage-bound 域函数**永久留 Python**，
按 ADR-0014 写法在 **ADR-0015**（`docs/zj-adr/0018-rust-migration-destination-redefined.md`（原 ADR-0015 已退役迁 `docs/durable/`））
定性为「工具编码边界导致的永久留置」。处置动作：

1. tk-50 / tk-51 降级为「Rust 编排壳」，不作为 gated equivalence port；其 `external_hold`
   从「等待 port 决策」改写为「引用 ADR-0015 · 永久留置 + 编排壳」，收口悬置。
2. 本 finding 处置为「已完成」（边界已定，观察闭环；同 finding:26 模式）。
3. 代价留痕：这缩小「纯 Rust 收口」范围——search/ingest/routing 链以「Python domain +
   Rust 编排壳」满足 Destination，非全 Rust。zj 已知悉。

> clap 缝（tk-47）另由 finding:26 归口，不在本 finding 处置范围。
