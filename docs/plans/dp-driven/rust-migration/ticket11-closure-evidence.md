# Ticket 11 收口结案证据（app wire + app lift：Destination 重定义后判据对齐）

日期：2026-11-29
结论：**ticket 11 关闭（已完成）**——按 ADR-0018 重定义的 Destination 收口，非「纯 Rust 化」达成。
性质：过程态证据（`docs/plans/`），结案事实以本文件 + DP carrier 记录为准；判据权威在 ADR-0018。

## 一、关闭判据（依据 ADR-0018）

ticket 11（ref `app-lift`，task 4）原目标「app wire + app lift 纯 Rust 化」的 blocks 是 9 与 10，
二者已全部完成 → 派生阻塞清除。但原目标本身与已生效的 ADR-0018 **判据冲突**：

- 原目标「纯 Rust」= `context.md` 11-27 建图时的 Destination（「原 Python 代码仅作参照、不再运行」）；
- ADR-0018（zj 11-29 拍板）已把 Destination 重定义为 **Rust 前门 + Python domain 委托**，
  并明写「现行形态 ≠ 纯 Rust 二进制，`app lift` 去 fallback 的工具动作**不应执行**」（§四）。

因此本票「完成」口径 = **wire 已达成 + lift 判据已按 ADR-0018 对齐并停止追纯 Rust**，
不是 `app lift` 工具动作被执行、不是纯 Rust 二进制产出、不是 gated port 全部通过。
这是判据对齐收口，与 ticket 8/9 的 disposition 收口同构，但依据的是 ADR-0018 而非已退役的四份旧 ADR。

## 二、wire 的实际达成（事实层）

| 项 | 事实 | 证据 |
|---|---|---|
| 进程前门 | `rust/app` 前门建成，`main.rs` 路由到 wire 单元或 `original::run` fallback | `main.rs:10/31/39` |
| 命令覆盖 | metrics-snapshot + 25 unit 命令前门（无独立 zkc CLI dispatch，见 tk-53） | ticket9 证据 §二 |
| replay 交付判据 | 199/199 passed、fallback 0.0%（0/199） | 本文件 §五 + ADR-0018 §六 |
| Q3 不变式 | 录制期 Python 原实现仍为唯一 oracle，Rust 测试仅回归不自证 | ADR-0018 §决策 1 |

## 三、lift 为何不执行（判据已消失）

`rust-anything app lift` 的工具定义是「replay fallback 0 + 每 unit gate 过后，去掉 fallback 与 kill switch，
把 unit 转为普通库，产出纯 Rust 二进制」。其前置**客观满足**（fallback 0% 已实测），
但 ADR-0018 已明确否决「纯 Rust」为 Destination：

- `rust/app` 仍保留 `original::run` fallback + `RUST_ANYTHING_UNIT_*` kill switch（`main.rs`/`original.rs`）——
  这是 ADR-0018 §四要求的**现行终态**，不是待清理的技术残留；
- domain 主体（search/ingest/routing）受 LLM/embedding 非确定性缝约束，永久留 Python（ADR-0018 §二 工具编码行）；
  仅凭「双运行时代价」不足以翻案，须先有可固化录制缝（ADR-0018 §决策 4）；
- CLI 语法的 size DoD 放宽入口须走新 ADR，不在本票执行（ADR-0018 §决策 4）。

执行 `app lift` 会违反 ADR-0018 —— 故「不执行 lift」是**遵章**，不是**未完成**。

## 四、诚实边界（本收口不冒充的事）

- 关闭 ≠ 纯 Rust：`original::run` fallback + kill switch 保留，双运行时永久化（ADR-0018 §三 代价已入账）。
- 关闭 ≠ 生产 Python 下线：`src/zkc/**` 仍是生产实现；「代码能力 ≠ 生产接线」caveat 不变
  （`apply_distill` 未注入、`scheduling.l2_target` 无生产调用者）。
- 关闭 ≠ 收益兑现：交付的是可证迁移 + 进程前门，不是生产落地、不是双运行时消除。
- 双运行时消除列为**有前置条件的技术债**（ADR-0018 §三），不在本票处理，不因关票隐没。
- 四份旧 ADR（0014–0017）已退役迁 `docs/durable/EXPIRED-*.md`，本收口一律引用现行 ADR-0018，不引旧编号作依据。

## 五、机械验证快照（收口时点 2026-11-29 11:34）

| 检查 | 结果 |
|---|---|
| `rust-anything app replay . --build rust/app/target/debug/metrics-snapshot` | **199/199 passed，fallback 0.0%（0/199）** |
| fallback + kill switch 客观存在 | `main.rs:10/31/39`、`original.rs:62-73`（ADR-0018 §四 现行终态） |
| `rust-anything app lift` 工具定义 | 去 fallback + kill switch → 纯 Rust 二进制；与 ADR-0018 冲突，不执行 |
| 判据权威 | ADR-0018（commit `2a737f3`）；context §Destination 时点同步（commit `5b7e40b`） |

## 六、对 ticket 12 的影响

ticket 12（docs 收口）的 block 是 11，本票关闭后派生阻塞清除。
ticket 12 是否随即关闭，属独立判断（其「ADR/架构长期文档收口」需单独核对 `ta-data-flow.md` 等），
本文件不代答、不自动连带关闭。
