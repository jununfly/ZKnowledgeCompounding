# Finding · scripts 弱候选：_slice_function / _is_roadmap_carrier 去留待按收益评估

状态：未完成（待 zj 按收益定性）。归属 **task 5**（scripts/ 运维脚本迁移）。
来源：finding:23（D2 动态代码消解）消解后遗留的独立观察——23 处置的是「动态代码 = blocker」，
本条处置的是「弱候选要不要迁」，两者不同原子。

## 观察

`scripts/`（Q1=B 纳入迁移范围，但属 CI/gate 工具层，非被 lift 的生产 app）有两个纯函数，
此前 finding:23 标为「弱候选」：

- `_slice_function(text, name) -> str | None`（`scripts/check_invariant.py:39`）
  按缩进截取 `def <name>` 函数体源码，供 invariant P3 判定；纯字符串处理，无 Storage / LLM / datetime / dataclass。
- `_is_roadmap_carrier(text) -> bool`（`scripts/zkc_authority_check.py:83`）
  解析 JSON 文本判断是否为 roadmap carrier；纯 `json.loads` + 结构校验，同上无阻塞依赖。

## 为何是「弱候选」（不是被工具边界卡住）

二者签名纯、理论可过 PyO3 bridge，**与 ADR-0015（Storage-bound）、finding:26（clap 缝）不同类**——
那里是工具无法机械对照，这里是**价值 + oracle 强度**问题：

1. **无直接单测**：仓库对这两个 helper 没有专门 unit test（只被 CI 脚本间接调用）。
   `record --from-tests` 取不到现成 case；要录只能手写定向输入 → 削弱 Q3「Python 原实现
   经真实测试冻结为 oracle」的独立性，等价证据强度低于其他切片。
2. **CI-tooling ≠ 生产 app**：Destination 是「生产路径 `app replay` 100%」，authority /
   invariant check 是**给迁移本身把守的门**，不是被迁移交付的运行产物。把它们 port 成 Rust
   属「工具的工具」，收益与迁移目标错配。

## 待 zj 评估（不代答）

- **A**：仍 port（补定向录制 case 顶替单测），换取「scripts 全量 Rust」的完整性指标。
- **B（推荐）**：定性为 **CI/gate 工具层永久留 Python**——非工具编码边界，而是「port 收益
  不匹配迁移目标 + 弱 oracle」，写进 ADR 区分于 ADR-0015 的边界类型。
- **C**：从迁移范围显式排除（Q1=B 时只覆盖 scripts 的运行时子集，CI 工具另论），记进
  `context.md §范围事实`。

## 与既有边界的关系

- finding:23：消解「动态代码 blocker」，本条承接其未覆盖的弱候选去留；二者互补。
- ADR-0015 / finding:26：不同边界类型（工具编码 / 库编码），本条是收益+oracle 判据，勿混归。

## 落定（2026-11-28，zj 拍板 = B）

zj 选 **B**：两个 helper 及同类 CI/gate 外壳**按收益永久留 Python**，写进
**ADR-0016**（`docs/zj-adr/0018-rust-migration-destination-redefined.md`（原 ADR-0016 已退役迁 `docs/durable/`）），
核心是把它与 ADR-0015 的**边界类型**分开——ADR-0015 = 工具编码边界（迁不动），
本条 = 价值 + oracle 强度边界（不值得迁、证据弱）。处置：

1. 本 finding 处置为「已完成」（观察闭环）。
2. 不削弱 Destination：留置的是 CI 门而非生产链（与 ADR-0015 的关键差异）。
3. 翻案须新 ADR + 补定向录制 case；finding:23 与 ADR-0016 互补不重叠。
