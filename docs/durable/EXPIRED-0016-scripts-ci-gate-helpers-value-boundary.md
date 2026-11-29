> ## ⛔ EXPIRED · 不再维护（2026-11-29）
>
> 本 ADR 已由 zj 决议退役，从 `docs/zj-adr/` 迁入 `docs/durable/`，**不再维护、不得作为现行决策依据**。
> 其技术定性（边界类型、可证性、失败模式）已被 ADR-0018 整体继承并重新表述；现行权威一律以
> `docs/zj-adr/0018-*.md` 为准。本文件仅作历史溯源，保留原文不涂改。
> 对其他编号 ADR 的引用仅为当时的历史指针，**不构成现行引用链**。

# ADR-0016 · scripts CI/gate 工具层留置：_slice_function / _is_roadmap_carrier 按收益永久留 Python（边界类型 = 价值 + oracle 强度）

日期：2026-11-28
状态：已接受（zj 拍板，finding:28 决议 = 选项 B）
关联：`docs/plans/dp-driven/rust-migration/finding-scripts-weak-candidates.md`（finding:28 载体，
derived-from finding:23）、`finding-schedule-dynamic-code.md`（finding:23，D2 消解）、
`decisions.md` Q1=B 段、`0015-storage-bound-adapters-permanent-python.md`（**须与本 ADR 区分边界类型**）、
ticket 13（D2 调研，已完成）、task 5（scripts 迁移）。

## 背景

`scripts/` 在 Q1=B 下纳入迁移范围。finding:23 已消解「动态代码 = 迁移 blocker」
（D2 解除），并遗留两个「弱候选」纯函数——本 ADR 处置其去留：

- `_slice_function(text, name) -> str | None`（`scripts/check_invariant.py:39`）：
  按缩进截取 `def <name>` 源码体，供 invariant P3 判定用。
- `_is_roadmap_carrier(text) -> bool`（`scripts/zkc_authority_check.py:83`）：
  解析 JSON 文本判断是否为 roadmap carrier，供 authority check 用。

二者签名纯、无 Storage / LLM / dataclass / datetime，**理论上可过 PyO3 bridge**。

## 决议（zj 2026-11-28，选项 B）

1. **两个 helper（及同类 CI/gate 外壳）永久留 Python**。
2. **边界类型 ≠ ADR-0015**——这是本 ADR 的核心区分：
   - ADR-0015 是**工具编码边界**：unit bridge `_enc` 无法编码 `Storage`/dataclass，
     脱离 Python oracle 后 diff/gate 失去机械对照 → 工具层面**不可证**。
   - 本 ADR 是**价值 + oracle 强度边界**：工具**能**证（纯函数可桥），但
     (a) **收益错配**——authority / invariant check 是给迁移本身把守的 **CI 门**，
         不是被 `app lift` 交付的生产运行产物；port 它们属「工具的工具」，
         与 Destination「生产路径 app replay 100%」不挂钩；
     (b) **弱 oracle**——仓库对这两个 helper 无直接单测，`record --from-tests` 取不到
         现成 case；只能手写定向输入，削弱 Q3「Python 原实现经真实测试冻结为 oracle」的独立性。
   → 留置理由是「不值得 + 证据弱」，**不是**「迁不动」。
3. **finding:28 处置为「已完成」**：观察已定性闭环。

## 后果

- **不削弱 Destination**：与 ADR-0015 不同，被留置的是 CI 工具而非生产 app 的
  search/ingest/routing 链，故「纯 Rust 收口」的**生产等价**口径不受影响；
  `scripts/` 中被真实使用的运行时子集（如 `daily_driver_schedule` 渲染层，tk43/44 已迁）
  仍按正常 port 处理。
- scripts 迁移的真实边界不变：已迁运行时函数、弱候选留置、外壳/编排/LLM/Storage 类留 Python。
- 边界不变式：本 ADR 不改变「录制期 Python 原实现为唯一 oracle」；
  若未来要「全 Rust 工具链自托管」，重提须**补定向录制 case**并出**新 ADR**，不得默认翻案
  （同 ADR-0014 / ADR-0015 的防翻案条款）。
- 与 finding:23 互补不重叠：23 管「动态代码是否 blocker」（已解除），本 ADR 管
  「弱候选是否值得迁」（按收益留置）；二者原子不同，勿混读。
