# ADR-0018 · Rust 迁移 Destination 重定义：Rust 前门 + Python domain 委托为现行终态

日期：2026-11-29
状态：已接受（zj 2026-11-29 拍板）

> **2026-12-01 局部更新（ADR-0019）**：本 ADR「Data Storage 确定性 SQL 写面属于永久双运行时成本」的含义已被 [ADR-0019](0019-data-storage-rust-write-owner.md) 局部取代——访问写面默认 owner 转 Rust。本 ADR 其余口径（前门 + 回退 + oracle 不变式、domain 逻辑边界分类学、CLI `size` 已由 ADR-0020 判定不翻案、Q2=C Web 退迁移）继续有效。
>
> **2026-12-01 CLI 翻案入口关闭（ADR-0020）**：§决策摘要 4 预留的「CLI `size` 翻案入口」已由 [ADR-0020](0020-cli-size-heuristic-verdict.md) 履行并判定**不翻案**——CLI 维持 Python owner，`size` 门禁 DoD 不放宽（13.4x 为声明式解析树系统性误报，记录在案）。
>
> **2026-12-02 domain 胶合层翻案（ADR-0022）**：§一「工具编码」行的「永久留 Python」现行处置已被 [ADR-0022](0022-domain-glue-rust-destination.md)（accepted，zj 2026-12-02 拍板）**局部取代**——domain 胶合层（search/routing/ingest 的 merge 与写决策）Destination 转 Rust 为语义真相源；provider 本体不翻（维持单一 Python 实现）。生产接线仍待 ADR-0022 §四 sB1–sB3 逐片门，门未过时现网行为照旧由 Python 执行。本 ADR 其余口径不变。

## 决策摘要（现行权威）

1. **Destination 为「Rust 前门 + Python domain 委托」**：`app replay` 以 100% / fallback 0%
   为交付判据（tk-9 收口实测 199/199、fallback 0%），domain 由 Python 真跑、
   Rust 侧承担进程前门与回归对照（「录制期 Python 原实现为唯一 oracle」不变式不变）。
   A 路径黑盒迁移基建已交付（`metrics_report` 11/11、fallback 0%），使 domain 迁移可证。
2. **四类边界的技术定性统一收口到本 ADR §一**，各类现行处置见该表。
3. **双运行时代价为现行终态的既定成本**：生产期 Rust↔Python 双运行时永久化——
   跨进程边界、序列化、版本耦合、两套部署、两个故障面。「能否机械证明等价」与
   「是否值得保留双运行时」是两个独立问题，不可混读。
4. **翻案入口收窄且明示**：CLI 语法 behavior 已 13/13 可证，
   唯一阻塞是 `size` 启发式（13.4x，阈值 3x，工具 5.0.0 无豁免 flag）。若未来 zj 决定为消除
   CLI 跨进程边界而放宽 definition-of-done，须走新 ADR + 显式证据，不得默认翻案。
     search/ingest/routing 链因 LLM/embedding 非确定性缝，**不能仅凭代价证据翻案**，
     须先有「可固化录制缝」的技术方案。（**2026-12-01 更新：该前置方案已由
     [ADR-0021](0021-domain-recording-seam-design.md) 确立——缝即既有注入点，
     canned provider + provider 出参化，无需改生产源码；**2026-12-02 后续：sA1–sA3
     三片已全部双证据收口（`app replay` 234/234、fallback 0%），胶合层 Destination
     已经 [ADR-0022](0022-domain-glue-rust-destination.md) 正式翻 Rust，生产接线按其
     §四 sB 门逐片另行推进。**）**

## 一、边界分类学（现行口径）

三类边界**不可混引**——合并不得压扁：

| 边界类型 | 可机械证 | 失败模式 | 代表函数 | 现行处置 |
|---|---|---|---|---|
| Q5 dataclass/Storage | 黑盒可证（A 路径） | unit bridge `_enc` 编不出 dataclass | `metrics_report` 之外的 7 个 `MetricInputs` 函数 | `metrics_report` 已走 A 路径迁 Rust；其余 7 个留 Python（report 中间计算，不造成生产双运行时） |
| 工具编码 | 不可（无 oracle）→ **方案已确立且三片已证（ADR-0021 canned 缝 + sA1–sA3 收口 234/234）** | bridge `_enc` 编不出 `Storage`/域对象；LLM/embedding 非确定性缝 | `search`/`ingest`/`routing` | ~~永久留 Python~~ → **胶合层 Destination 已转 Rust（[ADR-0022](0022-domain-glue-rust-destination.md)，2026-12-02）**，Rust unit 为语义真相源、Python 退现网实现 + 录制 oracle；provider 本体仍留 Python（0021 §决策摘要 3）；`zkc_capture` success path `not-ported` 与 `zkc_query` 全量 merge 的**生产接线**待 0022 §四 sB1–sB3 逐片门 |
| 价值 + oracle 强度 | 可桥但弱 oracle | 无单测 + 收益错配（CI 门非 app） | `_slice_function`/`_is_roadmap_carrier` | 永久留 Python；不在生产路径，与双运行时零关联 |
| 库/语法编码 | 可证（behavior 13/13） | 仅 `size` 启发式系统性误判（13.4x） | `cli.parse_args`/`_make_parser` | 留 Python；`rust/cli-clap-rs` 实证勿 enable；翻案入口已由 [ADR-0020](0020-cli-size-heuristic-verdict.md) 履行（判定不翻案，2026-12-01） |

## 二、技术损益

| 项 | 收益 | 负债 |
|---|---|---|
| 现行形态（Rust 前门 + Python 委托） | 前门进程壳可迁移、可 replay 证；domain 保持 Python 唯一 oracle、无自证风险 | 生产期双运行时永久化：跨进程、序列化、版本耦合、两套部署、两个故障面 |
| 翻案 CLI 到 Rust（未来选项） | 消除 CLI 入口的跨进程边界 | 294 行 Rust 命令树声明的维护成本；`size` DoD 需新 ADR 放宽 |
| 翻案 search/ingest/routing（未就绪） | 消除生产 domain 双运行时主体 | 需先解决 LLM/embedding 非确定性录制缝；当前无可行方案 |

**关键判断**：双运行时的主体是 `search`/`ingest`/`routing` 等 domain 函数，而它们恰是
「无 oracle、不可机械证」的边界——**仅凭代价证据不足以翻案**，必须先有可固化录制缝。
因此本 ADR 接受双运行时为现行终态，并把「消除它」列为有前置条件的技术债，而非立即行动项。

## 三、诚实边界（本 ADR 不冒充的事）

- 现行形态 **≠ 纯 Rust 二进制**：`rust/app` 仍有 `original::run` fallback + `RUST_ANYTHING_UNIT_*`
  kill switch；`app lift` 去 fallback 的工具动作未执行，按本 ADR 也不应执行。
- 现行形态 **≠ 生产 Python 下线**：`src/zkc/**` 仍是生产实现；「代码能力 ≠ 生产接线」caveat 不变
  （真蒸馏 `apply_distill` 未注入、`scheduling.l2_target` 无生产调用者）。
- 收口 **≠ 收益兑现**：ticket 9/10 交付的是可证迁移与前门，不是生产落地。
- **ticket 9 六子票终态口径**：tk-47/50/51/52/53/54 全部终态；按编排壳边界定性，tk-47/54/53
  的 zkc CLI 薄壳**未建、不重复立票**——这不是欠一个 dispatch 前门，禁止以「补前门」名义重开 ticket。
- 永久 caveat 不变：`CALIB_OVERRIDE_AT` 权重不可辨识；recorded-literal 阈值
  （ROT 0.9 / PRESSURE_DEFER 0.8 / D4 0.65 / distill 1）不得 promote 为 CALIBRATED。

## 四、验证证据（收口时点）

- `rust-anything app replay . --build rust/app/target/debug/metrics-snapshot`：**199/199、fallback 0%**（tk-9 收口实测）。
- `make test`：**671 tests OK**（tk-9 收口时点；本 ADR 为 doc-only，未改源码）。

## 五、范围边界（2026-11-27 zj 拍板）

- **Q1 = B（迁移范围）**：迁移对象为生产 `src/zkc/**` + `scripts/`（3,218 LOC）；
  `spikes/`（14 个历史实验探针，约 4,876 LOC）**不迁**，保留 Python 作研究档案，
  除非 zj 另有指示。`scripts/` 的动态代码 blocker 单列 ticket 13，已按 finding 23 消解
  （唯一真缝 `_import_meter` 加载的是 39 行零业务逻辑 CLI 转发层，纯逻辑在 `zkc.calibration`；
  `__import__("os")`×2 为伪缝），不构成迁移 blocker。
- **Q2 = C（Web 层）**：**不保留 Web**——`/browse`、`/review` 等 Web 能力退出迁移范围，
  无 Rust 对应实现，D3/D4/D5 随之关闭。这不等于生产 Python Web 已下线；
  `src/zkc/**` 仍是现行生产实现。
  **2026-12-01 处置评估（E 项）：Web 维持 Python 现网运行，定性收窄为「transport 壳」**——
  ① `b14d1aa` 已把业务逻辑剥离（`web.review→zkc.review`、`build_routers→zkc.routing`），
  Web 现为 1,109 行纯 FastAPI transport 壳，与 CLI/MCP 消费同一 domain 函数，无双运行时
  主体；② Rust 化收益为零（Rust 前门走 MCP stdio，无 HTTP 消费者；Q2=C 口径不变）；
  ③ 职能现状：每日循环 `/review/api/observe/auto` 已被 CLI `zkc daily` 取代（ADR-0007
  Form B 双入口等价，不删路由）；`/review` HITL UI + tombstone restore + `/browse`
  `/metrics` 读面仍是复审闭环唯一人机界面，`make serve` 与 dogfood drive 依赖其存活；
  ④ 退役为非目标——Web 是「非迁移对象 + 维持现网」，删除或冻结须由 zj 新决策发起。
- **Q3 = C + 修正**：Rust 测试仅作日常回归；录制/证明期以 Python 原实现为唯一 oracle，
  录制前不得改写 Python 测试。
- **Q4 = A**：`src/zkc/decay.py` 为首 port 切片（工具链与纪律证明），非长期范围约束。
