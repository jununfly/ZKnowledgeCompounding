# Ticket 12 收口结案证据（ADR / 架构长期文档收口）

日期：2026-11-29
结论：**ticket 12 关闭（已完成）**——ADR 权威链 + 架构 flow 页已对齐现行事实，无悬空引用、无过时断言。
性质：过程态证据（`docs/plans/`），结案事实以本文件 + DP carrier 记录为准；权威在 ADR-0018 + 架构页本体。

## 一、关闭判据

ticket 12（ref `docs`，task 4）原 hold「等待 lift」已随 ticket 11 收口失效（11-29 改写为「须独立核对 docs 后收口」）。
本票「完成」口径 = **长期文档不再误导后续**：权威链一致、过时陈述清零、架构 flow 页与代码事实对齐。
逐项核对结果如下，均非「文档全部重写」——只对齐与现行事实冲突处。

## 二、ADR 权威链对齐（本轮已成）

| 项 | 状态 | 依据 |
|---|---|---|
| ADR-0014/0015/0016/0017 | 退役：文件名+正文标 EXPIRED、迁 `docs/durable/`，不再维护 | commit `2a737f3`，四份 banner |
| ADR-0018（现行权威） | 继承四份技术定性 + Destination 重定义（Rust 前门 + Python 委托）+ 双运行时代价入账 | `docs/zj-adr/0018-*.md` |
| 失效路径引用 | decisions + 4 finding + context §Destination 全部改指 0018，旧路径零残留 | commit `2a737f3` 机械校验 |
| 活跃 ADR（0001-0013/cutover） | 零引用退役四份；0011/0012/0013/cutover 自带时点/superseded 注记 | 全量 review（18 份） |
| ADR-0009 source 标签 | 时点注记：11-11 zj 覆盖后 `CALIBRATED`/`CALIB_OVERRIDE_AT` | commit `5b7e40b` |

## 三、架构 flow 页对齐（本票核心交付）

`docs/architecture/ta-data-flow.md`（durable flow owner）大幅对齐现行代码事实：+225/-42 行，review 通过。

**关键纠偏**（旧文误导项 → 现行事实）：
- 摄入入口：旧文写 CLI `zkc capture`（不存在）→ 改为 MCP `zkc_capture` + Web `capture_note`，CLI 只控制面。
- 分流：LLM 失败≠离线兜底——`chat_json` 返回 None 属 `abstain-llm`；离线兜底仅在 `health()` 探活失败/`llm_available=False`（`lexical-only`/`abstain-offline`）。
- 检索：默认 `embedding`（768d），仅 `/browse` 走 `embedding_4096`；脱敏在 MCP handler，`/browse` 不脱敏。
- 标注率闸门：样本 `<10` 时 `rate=None`、`gate=open`（旧文误写 gate closed）。
- 调度触底：`floor_hit` 需 `verdict=='too_late'` 且到下界（旧文只写触下界）。
- 新增三条旁路：墓碑软删→TTL 真删（ADR-0013）、embedding 双列补齐/语料归档/更高维/claim 忠实度。
- 显式标注「代码能力 ≠ 生产接线」：`apply_distill` 未注入、`faithfulness.gate_new_claims` 仅 dogfood、`l2_target` 无生产调用者、`resolve_classify` 不回灌词法。
- `[planned]` Application Service 目标架构（adapters 直连 get_storage 为已登记偏差，不静默接受）。
- C4 三图（Context / Component as-is / Component planned）作为正文投影，明确 planned 图不读作运行时保证。

**review 时追加的精确化**：`decide_review` 真实定义在 `src/zkc/review.py`（`web/review.py` 仅 HTTP 适配 + re-export back-compat），正文与 Source map 已改正，避免读者找错文件。

**事实核查**（抽查关键断言，全部命中代码实物）：MCP capture 闸后 `initialize_decay`+`update_decay` / Web 无此步（`capture.py:105-106` vs `web/app.py:85-125`）；routing 四源语义（`routing.py:317-371`）；标注率 `<10` gate open（`scheduling.py:260-266`）；`floor_hit` 条件（`scheduling.py:235`）；`search` 默认 `column="embedding"`（`search.py:42`）、`/browse` `RETRIEVAL_COLUMN="embedding_4096"`（`browse.py:24`）；`is_blacklisted` 词形匹配（`transport/contract.py:58`）；`detect_injection_markers` 只 detect 不拦截（`mcp/injection.py:22-27`）；`zkc daily` 挂月扫、不调 `route_expired`（`cli.py:136-143`）。

## 四、诚实边界（本收口不冒充的事）

- 关闭 ≠ 所有长期文档零过时：ADR 正文保留历史原文（时点注记/EXPIRED banner 已标注），`docs/plans/` 过程态按历史记录保留；本票只保证**现行权威文档**一致。
- 关闭 ≠ Application Service 已实现：flow 页标 `[planned]`，该层仍无源文件。
- 关闭 ≠ 生产接线已补齐：「代码能力 ≠ 生产接线」caveat 不变（ADR-0018 §四）。
- 架构页只写「状态如何随时间迁移、谁触发谁」；列定义归 Data Storage 页，本票未双写（storage 页无删除时机陈述，flow 页不写列结构）。

## 五、机械验证快照（收口时点 2026-11-29 11:5x）

| 检查 | 结果 |
|---|---|
| `scripts/zkc_authority_check.py` | 0 unresolved leaks（3058 durable sources） |
| ta-data-flow.md mermaid 块配对 | 3 C4 图、6 fence 成对 |
| 旧 ADR 路径引用 | 全仓零残留（commit `2a737f3` 已校验） |
| 关键代码断言抽查 | 8 项全部命中实物（见 §三） |
| 新证据 hash | `2a737f3`/`5b7e40b` 命中 git |

## 六、收口后状态

全局 ticket 全部终态。R14 仍 open（独立风险观察项，不属迁移 ticket 链）；双运行时为 ADR-0018 登记的有前置技术债；Application Service 为 `[planned]` 架构目标。三者均不因 ticket 12 关闭而消失，各自在权威文档中有明确归属。
