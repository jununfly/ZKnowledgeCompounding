# Finding 29 · clap 版 port 全链实测：behavior 13/13、除 size 外全绿，size 结构性不可满足

状态：未完成（待 zj 定 disposition）。归属 task 3；`derived_from_finding=26`（form-②，
把 f26「真路=clap 版 port」的假设跑成实证）。日期 2026-11-28，本机 rust-anything 5.0.0。

## 做了什么

新 crate `rust/cli-clap-rs`（`bridge` 自同一 `pure_bridge.py` oracle），port.rs 用
**clap derive 声明命令树 + 折叠 `emit` 投影**（合法 argv → `vars(Namespace)` dict，键序对齐）。
完整循环实测（host）：

| 步骤 | 结果 |
|---|---|
| `record --count 0 --inputs <13 定向 case>` | **13 cases，0 threw**（fastapi 解耦后 `zkc.cli` 仍可无 fastapi 导入） |
| `build` | OK（PyO3 cdylib） |
| `diff` | **13/13 cases match** |
| `gate` | **12/13 pass**：fmt / clippy / cargo test / unsafe / lockfile / ported / literals / tests / error-cases / panics / build / api / **behavior** 全 pass |

## 唯一 FAIL：size

- `gate` size：**294 lines Rust / 22 lines Python = 13.4x**（阈值 3x）。
- 手搓 spike（`cli-parser-rs`）此前 258/22 = 11.7x → **clap 版反而略高**（声明式命令树 + 投影本身占行）。
- 折叠投影无效：size 由 clap **命令树声明**（7 子命令 + 嵌套 + 各 arg）构成，非投影循环；
  折叠后 285→294（fmt 展开注释）。
- `gate` **无 size 豁免 flag**；rust-anything 对不可 gate 单元的唯一正规出口是 `bridge --keep`。

## 结论（诚实读法）

1. **clap 解决了 f26 的「重造库」质疑**：解析由 clap 提供、behavior 13/13、clippy 干净——
   不再是手搓 parser。**但 size 仍不可满足**，阻塞点从「重造库」纯化为「LOC 比例启发式」。
2. **根因是分母**：unit 是 `pure_bridge.py` 薄委托（22 行），非真·语法 `cli._make_parser`
   （~68 行）。即便按真语法算 294/68 ≈ 4.3x，仍 >3x。**声明式 CLI 语法对「每 arg 一行」的
   argparse 天然冗长**，size 启发式对语法类 port 是**系统性误判**。
3. 因此 **tk54 按项目 definition-of-done（录制全匹配 **且** gate 通过）不算 gated port**——
   与手搓 spike 同一处置族，但 clap 版是更优的证据物（可留作实证，勿 `enable`）。

## 待 zj 定（不代答）

- **A**：出具 ADR，裁定 size 启发式对**声明式 CLI 语法**不适用，接受 clap 版为「带记录豁免的 gated port」
  （等价于放宽本类单元的 definition-of-done，须显式说明）。
- **B**：CLI parser 按 finding:26 同类「库/语法编码边界」**永久留 Python**（`bridge --keep`），
  clap crate 留作实证；tk-53 CLI dispatch 前门随之为 Python 壳（同 ADR-0015 编排壳口径）。
- **C**：缩小 ported 面（只 port 子集语法）——但仍受同一比例问题，收益存疑。

推荐 **B**：与 ADR-0015/0016 的边界分类学一致（这是「库/语法编码边界」的又一例），
且不改 definition-of-done；clap 实证写进 ADR 作为「已尽力用 crate、仍受 size 启发式限制」的记录。

## 落定（2026-11-28，zj 拍板 = B）

zj 选 **B**：把 zkc CLI 语法判定为**库/语法编码边界，永久留 Python**，写进
**ADR-0017**（`docs/zj-adr/0018-rust-migration-destination-redefined.md`（原 ADR-0017 已退役迁 `docs/durable/`）），
按 ADR-0014/0016 写法，并与 ADR-0015（工具编码）/ ADR-0016（价值+oracle）**显式区分边界类型**——
本条 = behavior 已可证（clap diff 13/13），仅 `size` 启发式对声明式语法系统性误判。处置：

1. **tk-47 / tk-54 转编排壳口径**：不再以「等 clap gated port」悬置；Rust 侧至多薄 dispatch 壳
   委托 Python `parse_args`，非 gated equivalence port。`rust/cli-parser-rs`（手搓）与
   `rust/cli-clap-rs`（clap）均留作实证，勿 `enable`。
2. 本 finding 处置为「已完成」（边界已定，实证闭环；同 finding:26 模式）。
3. 下游 tk-53（CLI dispatch 前门）随之趋向 Python 壳口径，但属另一票，本 ADR 不替它落定。
4. 翻案须新 ADR + 解决 size 启发式对语法的误判（或 rust-anything 提供豁免），不得默认翻案。
