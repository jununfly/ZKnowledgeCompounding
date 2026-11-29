> ## ⛔ EXPIRED · 不再维护（2026-11-29）
>
> 本 ADR 已由 zj 决议退役，从 `docs/zj-adr/` 迁入 `docs/durable/`，**不再维护、不得作为现行决策依据**。
> 其技术定性（边界类型、可证性、失败模式）已被 ADR-0018 整体继承并重新表述；现行权威一律以
> `docs/zj-adr/0018-*.md` 为准。本文件仅作历史溯源，保留原文不涂改。
> 对其他编号 ADR 的引用仅为当时的历史指针，**不构成现行引用链**。

# ADR-0017 · CLI 语法边界落定：zkc CLI parser 永久留 Python（库/语法编码边界，size 启发式对声明式语法系统性误判）

日期：2026-11-28
状态：已接受（zj 拍板，finding:29 决议 = 选项 B）
关联：`docs/plans/dp-driven/rust-migration/finding-cli-clap-gate-size.md`（finding:29，clap 全链实证）、
`finding-web-fastapi-import-coupling.md`（finding:26，argparse→clap 缝首发）、
`0014-q5-metrics-boundary-final.md`（先例）、`0015-storage-bound-adapters-permanent-python.md`
（**边界类型须与本 ADR 区分**）、`0016-scripts-ci-gate-helpers-value-boundary.md`；
ticket 47（cli-parser 手搓 spike）、ticket 54（cli-clap-port）、ticket 53（cli-dispatch-door）、task 3。

## 背景

tk-54「clap 版 port」是 finding:26 指出的可门化真路。本机实测（rust-anything 5.0.0，
新 crate `rust/cli-clap-rs`，同一 `pure_bridge.py` oracle）：

- `record` 13 / 0 threw → `build` ok → `diff` **13/13 match** → `gate` **12/13 pass**。
- 唯一 FAIL：**`size` 294 lines Rust / 22 lines Python = 13.4x**（阈值 3x）。手搓 spike
  （`rust/cli-parser-rs`）此前 258/22 = 11.7x，同 FAIL。
- `rust-anything gate` **无 size 豁免 flag**；对不可 gate 单元的唯一正规出口是 `bridge --keep`。

关键事实：与 ADR-0015 不同，**本 unit 的 behavior 是可证的**（clap diff 13/13），阻塞点
**纯**是 `size` 这个 LOC 比例启发式——它假设「>3x = 重造了库该提供的代码」，但 argparse→clap
的**声明式命令树本身冗长**（7 子命令 + 嵌套 + 每 arg），相对 `pure_bridge.py` 薄委托（22 行
非真语法 ~68 行）必然超阈。折叠投影无效（size 由命令树声明构成，非投影循环）。

## 边界类型对照（本 ADR 的核心，三条不可混引）

| ADR | 边界类型 | 可否机械证 | 失败模式 | 代表函数 |
|---|---|---|---|---|
| 0015 | 工具编码（Storage/dataclass） | **不可**（bridge `_enc` 编不出 → 无 oracle） | diff/gate 无从对照 | `search`/`ingest`/`routing` |
| 0016 | 价值 + oracle 强度 | 可桥但弱 oracle | 无单测 + 收益错配（CI 门非 app） | `_slice_function`/`_is_roadmap_carrier` |
| **0017** | **库/语法编码（声明式语法）** | **可证**（behavior 13/13） | **仅 `size` 启发式系统性误判** | `cli.parse_args` |

## 决议（zj 2026-11-28，选项 B）

1. **zkc CLI 语法（`cli.parse_args` / `_make_parser`）永久留 Python**，定性为
   **库/语法编码边界**——既非业务不可迁、也非 behavior 不可证，而是「已用 clap（官方 crate）
   重写后，rust-anything 的 size definition-of-done 仍因语法固有冗长而判 FAIL 且无豁免」。
2. **tk-47 / tk-54 转「编排壳」口径**：其 Rust 侧至多是薄 dispatch 壳委托 Python 解析，
   不作为 gated equivalence port；`rust/cli-parser-rs`（手搓）与 `rust/cli-clap-rs`（clap）
   均留作实证，**勿 `enable`、勿当已迁单元参与 `app wire`/`map`**。
3. **finding:29 处置为「已完成」**：实证与定性闭环（同 finding:26 模式）。

## 后果

- **不削弱生产 Destination**：被留置的是「argparse 语法解析」这一段，且它是**已验证等价**
  （13/13）后因 size 才不接线——比 ADR-0015 更轻。CLI 运行时行为仍由 Python 原实现保证；
  Rust 侧若需前门，走薄壳委托（同 ADR-0015 编排壳口径）。
- **正面**：tk-47/54 的「等 clap gated port」悬置解除——已定性为永久留 Python 的库/语法边界，
  不是「还没做」；clap 实证坐实了 finding:26 的假设并给出量化（13.4x、无豁免）。
- 下游影响（本 ADR 不替它落定）：**tk-53 cli-dispatch 前门**原 blocks 于 47/54，现 47/54 转留 Python，
  tk-53 亦趋向 Python 壳 / 前门另议；是否随 adapters 整体收口由后续票处置。
- 边界不变式：本 ADR 不改变「录制期 Python 原实现为唯一 oracle」；重提 CLI 语法迁移须
  (a) rust-anything 提供 size 豁免/阈值配置，或 (b) 新 ADR 显式放宽本类单元的 definition-of-done
  ——二者皆须留证据，不得默认翻案（同 0014/0015/0016 防翻案条款）。

## 时点更新（2026-11-29，ticket 9 收口后）

> 本节只同步事实进度，**不涂改上方决策正文、不翻案**。

- 上方「下游影响：tk-53 亦趋向 Python 壳 / 前门另议；是否随 adapters 整体收口由后续票
  处置」为 2026-11-28 的时点陈述，现已落定：ticket 9（adapters）于 2026-11-29 收口，
  tk-47/50/51/52/53/54 全部终态。tk-53 的 zkc CLI 薄壳**未建**（按编排壳口径，
  47/54/53 的薄壳不重复立票）——这不是「还欠一个 dispatch 前门」，而是边界定性后
  该前门按永久 Python 壳处置，收口口径见 `ticket9-closure-evidence.md`（过程态、非权威）。
- 本 ADR 决策本体（CLI 语法永久留 Python、size 启发式误判、clap 实证勿 enable）不变。
- 残留指向 ticket 11：「纯 Rust 化」判据与本 ADR 冲突，hold 已改写为待 zj 重定义。
