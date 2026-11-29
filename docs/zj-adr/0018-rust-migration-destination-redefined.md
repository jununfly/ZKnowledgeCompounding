# ADR-0018 · Rust 迁移 Destination 重定义：Rust 前门 + Python domain 委托为现行终态

日期：2026-11-29
状态：已接受（zj 拍板；「当时为加速推进做的 ADR 没问题，现在 context 不同了应及时更新」）
取代：ADR-0014 / ADR-0015 / ADR-0016 / ADR-0017（四份已标 EXPIRED、迁入 `docs/durable/`，仅作历史溯源）
关联：`docs/plans/dp-driven/rust-migration/context.md` §Destination（时点同步，过程态非权威）、ticket 9/11 收口链。

## 决策摘要（现行权威）

1. **Destination 重定义为「Rust 前门 + Python domain 委托」**，不再是 2026-11-27 建图时的
   「ZKC 纯 Rust 实现：原 Python 代码仅作参照、不再运行」。`app replay` 仍以 100% / fallback 0%
   为交付判据（tk-9 收口实测 199/199、fallback 0%），但那条链上的 domain 由 Python 真跑、
   Rust 侧仅承担进程前门与回归对照（Q3「录制期 Python 原实现为唯一 oracle」不变式不变）。
2. **四份边界 ADR 的技术定性整体继承**，统一收口到本 ADR（见 §边界分类学）；其文件退役到
   `docs/durable/EXPIRED-00{14,15,16,17}-*.md`，编号锚点保留作历史，但不再维护、不作现行引用。
3. **双运行时代价正式入账**（这是本 ADR 相对四份旧 ADR 的实质新增，旧 ADR 从未定价）：
   生产期 Rust↔Python 双运行时永久化——跨进程边界、序列化、版本耦合、两套部署、两个故障面。
   四份旧 ADR 解决的是「能否机械证明等价」，**不是**「是否值得保留双运行时」，二者不可混读。
4. **翻案入口收窄且明示**——按 ADR-0017 自设入口：CLI 语法 behavior 已 13/13 可证，
   唯一阻塞是 `size` 启发式（13.4x，阈值 3x，工具 5.0.0 无豁免 flag）。若未来 zj 决定为消除
   CLI 跨进程边界而放宽 definition-of-done，须走新 ADR + 显式证据，不得默认翻案。
   ADR-0015 的 search/ingest/routing 链因 LLM/embedding 非确定性缝，**不能仅凭代价证据翻案**，
   须先有「可固化录制缝」的技术方案。

## 一、为什么重定义（context 变了）

- **四份旧 ADR 是「加速推进」决策**：2026-11-28 为解除 lift 链悬置（tk-47/50/51/53/54/15），
  把「暂时不能机械证明等价」的单元定性为永久留 Python。zj 明确认可当时决策无误——
  本次不是翻案、不是承认实施失败，而是**当时设定的前提（A 路径基建）现已兑现**。
- **触发事实**：`finding:27` 当时列的三选一里，选项 A「等 `app record --effects / --db-dump`
  基建就绪后逐个黑盒录制」被标注为可行；zj 为加速选 C。现在 ticket 45 已交付
  `metrics_report(store)` 的 A 路径黑盒迁移（11/11、fallback 0%），基建前提成立。
- **代价从未定价**：旧 ADR 的「后果」段写「代价 = 缩小纯 Rust 收口范围」，但只描述范围、
  不评估损益。2026-11-29 重审把「双运行时永久化」作为技术负债正式记账（见 §三）。
- **ticket 11 判据冲突**：原目标「app lift 纯 Rust 化」与四份旧 ADR 直接矛盾；
  `context.md` §Destination 已先行做时点更新（commit `5b7e40b`），本 ADR 是其持久权威落点。

## 二、边界分类学（继承四份旧 ADR，现行口径）

三类边界**不可混引**——这是从 ADR-0015/0016/0017 继承的核心语义资产，合并不得压扁：

| 边界类型 | 可机械证 | 失败模式 | 代表函数 | 现行处置 |
|---|---|---|---|---|
| Q5 dataclass/Storage（原 0014） | 黑盒可证（A 路径） | unit bridge `_enc` 编不出 dataclass | `metrics_report` 之外的 7 个 `MetricInputs` 函数 | `metrics_report` 已走 A 路径迁 Rust；其余 7 个留 Python（report 中间计算，不造成生产双运行时） |
| 工具编码（原 0015） | 不可（无 oracle） | bridge `_enc` 编不出 `Storage`/域对象；LLM/embedding 非确定性缝 | `search`/`ingest`/`routing` | 永久留 Python；Rust 侧编排壳委托；`zkc_capture` success path 按 ADR-0015 返回 `not-ported` |
| 价值 + oracle 强度（原 0016） | 可桥但弱 oracle | 无单测 + 收益错配（CI 门非 app） | `_slice_function`/`_is_roadmap_carrier` | 永久留 Python；不在生产路径，与双运行时零关联 |
| 库/语法编码（原 0017） | 可证（behavior 13/13） | 仅 `size` 启发式系统性误判（13.4x） | `cli.parse_args`/`_make_parser` | 留 Python；`rust/cli-clap-rs` 实证勿 enable；翻案入口见 §决策 4 |

## 三、技术损益（本 ADR 新增，旧 ADR 未定价）

| 项 | 收益 | 负债 |
|---|---|---|
| 现行形态（Rust 前门 + Python 委托） | 前门进程壳可迁移、可 replay 证；domain 保持 Python 唯一 oracle、无自证风险 | 生产期双运行时永久化：跨进程、序列化、版本耦合、两套部署、两个故障面 |
| 翻案 CLI 到 Rust（未来选项） | 消除 CLI 入口的跨进程边界 | 294 行 Rust 命令树声明的维护成本；`size` DoD 需新 ADR 放宽 |
| 翻案 search/ingest/routing（未就绪） | 消除生产 domain 双运行时主体 | 需先解决 LLM/embedding 非确定性录制缝；当前无可行方案 |

**关键判断**：双运行时的主体是原 0015 的 domain 函数（search/ingest/routing），而它们恰是
「无 oracle、不可机械证」的边界——**仅凭代价证据不足以翻案**，必须先有可固化录制缝。
因此本 ADR 接受双运行时为现行终态，并把「消除它」列为有前置条件的技术债，而非立即行动项。

## 四、诚实边界（本 ADR 不冒充的事）

- 现行形态 **≠ 纯 Rust 二进制**：`rust/app` 仍有 `original::run` fallback + `RUST_ANYTHING_UNIT_*`
  kill switch；`app lift` 去 fallback 的工具动作未执行，按本 ADR 也不应执行。
- 现行形态 **≠ 生产 Python 下线**：`src/zkc/**` 仍是生产实现；「代码能力 ≠ 生产接线」caveat 不变
  （真蒸馏 `apply_distill` 未注入、`scheduling.l2_target` 无生产调用者）。
- 收口 **≠ 收益兑现**：ticket 9/10 交付的是可证迁移与前门，不是生产落地。
- 永久 caveat 不变：`CALIB_OVERRIDE_AT` 权重不可辨识；recorded-literal 阈值
  （ROT 0.9 / PRESSURE_DEFER 0.8 / D4 0.65 / distill 1）不得 promote 为 CALIBRATED。
- 本 ADR **不翻案**四份旧 ADR 的技术定性，只退役其文件载体并统一表述；编号 0014–0017
  保留作历史锚点，任何对它们的引用应改指本 ADR。

## 五、retired ADR 索引（编号锚点 → 现行位置）

| 旧编号 | 退役文件 | 技术定性继承到本 ADR |
|---|---|---|
| 0014 | `docs/durable/EXPIRED-0014-q5-metrics-boundary-final.md` | §边界分类学 Q5 行 |
| 0015 | `docs/durable/EXPIRED-0015-storage-bound-adapters-permanent-python.md` | §边界分类学 工具编码行 |
| 0016 | `docs/durable/EXPIRED-0016-scripts-ci-gate-helpers-value-boundary.md` | §边界分类学 价值+oracle 行 |
| 0017 | `docs/durable/EXPIRED-0017-cli-grammar-library-boundary-permanent-python.md` | §边界分类学 库/语法行 + §决策 4 翻案入口 |

## 六、验证证据（收口时点）

- `rust-anything app replay . --build rust/app/target/debug/metrics-snapshot`：**199/199、fallback 0%**（tk-9 收口实测）。
- `make test`：**671 tests OK**（tk-9 收口时点；本 ADR 为 doc-only，未改源码）。
- 四份旧 ADR 的技术引用无悬空：编号锚点保留于 §五，过程态文档历史引用按 §四 处理。
