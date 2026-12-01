---
doc-kind: adr
authority: historical
status: accepted
---
# ADR-0020 · CLI `size` 启发式判定：维持 CLI Python owner，`size` 门禁 DoD 不放宽

日期：2026-12-01
状态：已接受（zj 2026-12-01 拍板：Rust 默认的例外条款——留用 CLI Python 的收益足够高；履行 ADR-0018 §决策摘要 4 预留的「翻案入口 = 新 ADR」承诺，判定为**不翻案**）

## 决策摘要（现行权威）

1. **`zkc` CLI（`src/zkc/cli.py`，289 行，Form B 每日循环入口）维持 Python owner**，不迁 Rust；`rust/cli-clap-rs` PyO3 实证仓**保持归档、勿 enable**（承接 ADR-0018 §一「库/语法编码」行口径）。
2. **`size` 门禁 DoD 不放宽**：3x 阈值对其余 unit 仍是承重检查（检出「crate 可折叠」误移植），不因单一误报类而削门。`rust/cli-clap-rs` 的 size FAIL（13.4x）记录为**声明式解析树的系统性误报类**（见 §二），不是放行理由。
3. **履行 ADR-0018 §决策摘要 4 的承诺**：该条预留「若未来 zj 决定消除 CLI 跨进程边界而放宽 DoD，须走新 ADR + 显式证据」。本 ADR 即该入口，判定为不翻案；同时把翻案条件写实（§四），使「未来选项」有可检验的触发器而非悬置。
4. **不修工具**：`rust-anything` 5.0.0 的 gate 无 size 豁免 flag（实测 `gate --help` 仅 `--json`/`--node-arg`）。给外部工具加豁免属上游改动，且即使加了，按 §三 本仓也没有启用该 port 的生产理由。

## 一、证据（本会话实跑复证，2026-12-01）

- `rust-anything gate rust/cli-clap-rs`：**11 项 pass**（fmt/clippy/cargo test/unsafe/lockfile/ported/literals/tests/error cases/panics/build/api/**behavior 13/13 recorded cases match**），**唯一 FAIL = size**：
  `294 lines of Rust for 22 lines of Python (13.4x); over 3x usually means code a crate already provides…`
- 工具 `rust-anything 5.0.0`，gate 子命令无 size 豁免 flag。
- 移植对象 `spikes/spike-28-cli-parser/pure_bridge.py` 共 22 行，是 `parse_args`/`_make_parser` 的声明式 argparse 树；Rust 侧 clap builder 树 294 行（`src/port.rs`），1,773 行实证仓已随 `dde6df4` 入库归档。
- 生产调用面：`zkc daily/meter/p64/decide`（ADR-0007 授权的去服务器化每日循环）经 `python -m zkc.cli` 走 argparse——**生产不存在 Rust CLI 前门**；Rust 前门是 MCP stdio（`rust/app/src/mcp_stdio.rs`），不消费 argparse。

## 二、为什么 13.4x 是系统性误报而非移植质量缺陷

`size` 阈值的启发式假设是「>3x ≈ 代码折叠不足或 crate 已有现成实现」。argparse→clap 属**声明式 API 形态差**：Python 侧一行 `add_argument` 声明，Rust clap 需要逐参数 builder 链，膨胀率由 API 形态决定、与实现质量无关。22→294（13.4x）里没有可折叠的重复，也没有可替代 clap 的现成 crate（PyO3 桥接 + argparse 语义等价是本移植的固有体量）。**这是误报类，不是质量问题**——但「单个误报类不足以放宽承重阈值」，放宽的代价是其余 unit 的折叠类缺陷失去门禁保护。

## 三、技术损益

| 项 | 收益 | 负债 |
|---|---|---|
| 维持 CLI Python（本判定） | 零新增维护；`size` 门禁阈值保持承重；与 ADR-0018 §三「薄壳未建不补前门」口径一致；CLI 今日是单一运行时面，迁 Rust 反而**制造** CLI 双运行时 | `rust/cli-clap-rs` 1,773 行归档仓留在树内作证据（零维护成本） |
| 翻案：放宽 size + enable port | 消除 CLI 入口（若未来有 Rust CLI 壳）的跨进程边界 | 无生产消费者（Rust 前门走 MCP stdio）；294 行 clap 树的维护成本；削弱门禁；与 ADR-0018 §三冲突 |

**关键判断**：与 tk5（迁移执行器）同类——翻 Rust 的收益在生产上为零，而门禁完整性与口径一致性是真实成本。「Rust 默认」在此触发 ADR-0019 §决策摘要 1 的同一例外条款。

## 四、翻案条件（可检验触发器，非悬置）

仅当**同时**满足以下条件时才重开：
1. 生产出现 Rust CLI 壳的真实需求（如 Rust 前门需要 argparse 兼容入口、或 CLI 成为部署瓶颈）——即 ADR-0018 §三「薄壳未建」前提被 zj 新决策推翻；
2. behavior 证据保持 ≥13/13（已具备，随归档仓持续可复跑）；
3. size 处置有明确出口：要么上游 rust-anything 提供豁免 flag（带 recorded-literal 说明），要么本 ADR 被新 ADR 显式取代并说明阈值削弱的补偿门禁。

## 五、诚实边界（本 ADR 不冒充的事）

- 本判定**不否定** behavior 13/13 的可证性结论——ADR-0018 §一「库/语法编码可证」不变；不可证的从来不是 behavior，而是 `size` 门禁的形态差。
- 本判定**不解除** `rust/cli-clap-rs` 的归档属性：它是「可证迁移基建对未来翻案仍有价值」的证据，不是半成品功能。
- domain 逻辑（search/ingest/routing）的留 Python 口径由 ADR-0018 分类学独立支撑，本 ADR 不触及。

## 六、与 ADR-0018 的关系

- ADR-0018 §决策摘要 4 预留的「CLI 翻案入口」由本 ADR 关闭（判定不翻案）；其 §一「库/语法编码」行的「翻案入口见 §决策摘要 4」改指本 ADR。
- ADR-0018 其余口径（前门 + 回退 + oracle 不变式、domain 分类学、Q2=C）不变。ADR-0019 与本 ADR 均为 0018 的局部收窄/关闭，三者互不越界。

## 验证证据（决策时点）

- `rust-anything gate rust/cli-clap-rs` 实跑输出：11 pass / 1 FAIL(size 13.4x)，behavior 13/13（本会话 HEAD `39a2d1a` 复证）。
- `rust-anything --version` = 5.0.0；`gate --help` 无 size 豁免选项。
- `src/zkc/cli.py` 289 行；`pure_bridge.py` 22 行；`port.rs` 294 行（gate 报告）。
- 本 ADR 为 doc-only，未改源码。
