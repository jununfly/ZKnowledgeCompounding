# sB3 · Web capture 入口处置（ADR-0022 §五 Open-2 · 设计票收口）

> **✅ 三项拍板（zj 2026-12-02）**：D1 = Open-2 选项 **(ii) web 改经 Rust 前门**；
> D2 = encoder 向量供给**并入 sB3 实现**（ticket:28）；D3 = 守卫范围**按推荐**
> （parity 钉 Rust face，make test 三分支）。ticket:25 设计票清 hold 置已完成。

sB1（query 面）+ sB2（MCP capture 面）均已收口翻 Rust；「代码能力 ≠ 生产接线」caveat
**现仅剩 Web ingest 面**：`src/zkc/web/app.py:103` 的 `POST /capture` → `capture_note` →
Python `ingest_with_routing` 直调。Web 壳本身是 ADR-0018 Q2=C **非迁移对象**（FastAPI+SSR
维持 Python），但翻案后它成了「已翻面胶合层的现网执行体」——Open-2 待拍板。

## 现状证据（2026-12-02 @ `7e06b8d`）

- `web/app.py:100-124` `capture_note`：拆 title/content → `ingest_with_routing` → 返回
  摘要 dict（node_id / track / confidence / vague / source / aborted / llm_track /
  lexical_track / lexical_gate / lexical_gate_source）。前端 JS 仅消费 `j.vague`。
- Web capture **不走** capture profile 面（无 injection 检测、无 decay 初始化、无 audit）——
  该语义只在 MCP `capture_documents`（现 = Rust `capture_domain::run_capture`）。
- Rust 侧生产面已就绪：`run_capture`（`capture_domain.rs`）= injection → health →
  /api/chat → 词法 fit → sA2 merge → node INSERT → VAGUE enqueue；生产响应含真实 uuid、
  不含 confidence/aborted/llm_track/lexical_track（RoutingResult 字段在 items 里只有
  routing_source）。
- 守卫现状：`make test` 行为测试（`test_web_capture.py` 等，注入 routers/memory store）
  钉住 Python 路径；Rust 语义由 `unit-capture-*` 3 案 replay 钉住（250/250）。

## Open-2 三选项（ADR-0022 §五 :77）

| 选项 | 内容 | 代价 / 收益 |
|---|---|---|
| (i) 豁免留痕 | web=Python 壳维持现网，`make test` 守卫语义不漂移 | 最便宜；caveat 永久保留、靠测试抑制漂移（无消除） |
| (ii) web 改经 Rust 前门 | `POST /capture` 改调 Rust `run_capture`（生产执行体），kill-switch 退 Python 路径 | caveat 消除；web 契约要适配 + 新增注入/decay 行为差异需记账 |
| (iii) 写入口收敛 MCP、web 保读面 | 撤 web `/capture`，捕获只走 MCP `zkc_capture` | 单写入口最彻底；破坏 web 快捕获 UX（localhost 单用户场景） |

## 待拍板决策点

### D1 · Open-2 选型（核心）

推荐 **(ii) web 改经 Rust 前门**：
- 执行体：web shell 以 subprocess 调 `metrics-snapshot unit-capture capture '<json>'`
  （与 MCP 生产面**共函数** = `run_capture`，真实 uuid；DSN 从 `ZKC_PG_DSN`）。
  subprocess 频次 = 每次 POST 一发，localhost 单用户可接受。
- 响应适配：web shell 从 run_capture 输出投影回现摘要形状。**缺口**：confidence /
  aborted / llm_track / lexical_track 不在 items 里——须扩 `run_capture` items 带上
  RoutingResult 字段（capture.py 契约 items 本无这些字段 ⇒ 属 Rust 面扩展，
  需重录 3 条 `unit-capture-*` 金标；Python capture.py 不动）。
- kill-switch：`RUST_ANYTHING_WEB_CAPTURE=off|original` → web 回退 Python
  `ingest_with_routing` 路径（0019 §四4 同款双退路）。
- 行为差异记账（有意、非回归）：web 捕获新增 injection 留痕字段与 decay 初始化语义
  （前端不用即无感）；响应 adapter 只透传 web 契约字段。
- 否决 (i)：caveat 不消除，与 ADR-0022「定 Destination、逐片接生产」目标相悖；
  否决 (iii)：撤入口伤 UX，web 读面与 capture 面共享 store 的骨架（P4.2/P5.2）不受影响
  的前提下无必要。

### D2 · sB2 转来的 encoder 向量供给延期子票（ticket:28）

capture 面写 node 时 `embedding NULL`（Python 现网同样为 NULL，非等价回归，纯增强）。
推荐：**并入 sB3 作独立子票**（ticket:28 已开，阻塞在 ticket:26 后）——实现 =
capture 面接 sB1b transport（`embed_once`）→ INSERT 带 embedding → query 面 merge
embedding 分支自然生效；新行为不以 Python 等价验收（sB1b 同款口径）。若 zj 判暂不必要，
ticket:28 关闭为 cancelled 即可。

### D3 · web 侧录制/守卫范围

推荐：**byte-parity 仍钉在 Rust face**（unit-capture 3 案 + 新增 items 字段重录）；
web 层不加 replay case（web=壳，无语义）——`make test` 行为测试改造为：
① Rust 前门路径（subprocess + PG/fake-ollama 环境标记跳过或 CI 可用 fake）；
② kill-switch 退 Python 路径（无外部依赖，注入 routers 既有测法）；
③ 响应 adapter 纯函数单测（run_capture 输出 → web 摘要投影）。

## DoD 草案（拍板后展开）

- web `POST /capture` 生产执行体翻 Rust（run_capture 单真相源）；双退路实测。
- run_capture items 扩 RoutingResult 字段；`unit-capture-*` 重录 + replay 全绿。
- web 行为测试三分支 + adapter 单测；`make test` 基线不破。
- 对账回写：ADR-0022 §五 Open-2 ✅ + §七 caveat 全清；`context-sB3.md` 语料；
  dp-driven task 5 收口。

## ✅ ticket:26 `sB3-web-wire` 落地（2026-12-02）

Open-2 选项 (ii) 接线完成：
- **Rust 面扩展（opt-in，默认面字节不变）**：`run_capture` 增 `web_face` 旗标——true 时
  items 追加 RoutingResult 摘要字段（confidence/aborted/llm_track/lexical_track/
  lexical_gate/lexical_gate_source，`Lexical` 增 `gate_source`），且 unit 面不投影 uuid
  （web 需真实 node_id）；`capture.py` items 契约不动 ⇒ **既有 3 条 `unit-capture-*`
  金标零重录**（设计票原「重录 3 金标」被 opt-in 方案取代，复证 1/1 × 3 通过）。
  MCP 契约面显式传 `false`。
- **web 前门**（`web/app.py`）：`POST /capture` → `rust_front_selected()` 选型
  （kill-switch `RUST_ANYTHING_WEB_CAPTURE=off|original|0` > 注入缝（显式注入 store/
  routers = 测试）> `ZKC_PG_DSN` 缺失 > 二进制缺失，任一命中 → Python
  `ingest_with_routing` 既有行为不变）→ `rust_capture_note` subprocess
  `unit-capture capture --web_face`（`ZKC_RUST_CAPTURE_BIN` 可覆盖，缺省
  `rust/app/target/debug/metrics-snapshot`；base_url 取 `decision_router.client.base_url`，
  corpus 透传）→ `capture_summary_from_rust` adapter 投影回 web 摘要契约。
- **守卫三分支**（`tests/test_web_capture_front.py`，6 条）：adapter 纯函数单测 ×2、
  选型矩阵 ×3、e2e ×1（`ZKC_SB3_E2E=1`+DSN+fake-ollama 门控，实跑 OK）。
- **门实跑**：`cargo build` 0 警告、`cargo test` 15/15；`app replay` **250/250、
  fallback 0%**；`make test` **680 OK**（674 基线 + 6 新，e2e 默认 skip）。
- **踩坑**：e2e 测试 title 须以 `@@ingest@@` **前缀**命中 dump.sh `NOT LIKE` 谓词
  （首跑误用中缀，已清库行 + 修测试）。

剩余：ticket:27 `sB3-recording`（web 前门 e2e 固化为环境门控 CI 面评估 / 或按 D3 维持
Rust-face parity 已足）、ticket:28 `sB3-encoder-supply`（capture 面 encoder 向量供给，
均已解阻塞）。

## ✅ ticket:28 `sB3-encoder-supply` 落地（2026-12-02）· DoD「encoder 向量供给」补课完成

capture 面 encoder 向量供给（sB2 如实入账的延期项）：
- **opt-in 供给**：`run_capture` 增 `encoder` 对象参数（形状同 `zkc_query` encoder：
  {base_url?, model?, dim?, timeout?}，缺省 nomic-embed-text/768/60s）——在场时逐 doc 对
  `text_for_routing` 走 sB1b `embed_once` → INSERT 带 embedding（`node.embedding` 列无固定
  维度）；**Err → NULL 降级绝不抛**（sA1 纪律，召回面该 node 自然缺席）。缺省无对象 =
  `embedding NULL` == Python capture 现网 ⇒ 既有金标零重录（replay 250/250 复证）。
  主阀：`RUST_ANYTHING_MCP_ENCODER=off|original|0`（zkc_query 同款）即使带对象也退 NULL。
- **接线三面**：MCP `zkc_capture`（`arguments.encoder` 透传；schema 暴露面留后续 transport
  壳改动，同 sB1 备注 style）；unit 面（args `encoder`）；web 面（`ZKC_CAPTURE_ENCODER=1`
  env 阀 + `ZKC_ENCODER_URL`/`ZKC_OLLAMA_URL`，`create_app` 构造 cfg 传 payload）。
- **可观察面**：web_face items 增 `embedding_present`（默认面 parity 不暴露——Python oracle
  契约无此字段）；e2e 断言走 DB 读回。
- **e2e 双案**（环境门控，实跑 OK）：happy（fake embed → `embedding` 非空落列）+
  降级（死端口 55437 → capture 200、embedding NULL）。
- **踩坑（重要，两个真 bug）**：
  1. **create_app 遮蔽缝**：`decision_router = decision_router or built_dr` 遮蔽原参后，
     路由闭包里的 `rust_front_selected` 把 built 路由误判成「注入缝」→ **web 实际从未走
     Rust 前门**（ticket:26 的 e2e 假绿——实为 Python 路径打本机 Ollama）。修复：选型在
     遮蔽前用原始入参拍定（`use_rust_front` 启动期常量）。
  2. **subprocess JSON 形状**：unit face 契约是 `<fn> <json-array>`（`unit_args` 用
     `Vec<Value>` 反序列化），web 曾传裸 object → 必败 `invalid type: map`。修复：包一层数组。
  修复后 Rust 前门 e2e 首次真实走通（此前 ticket:26 的「e2e OK」结论作废重证）。
- **门实跑**：`cargo build` 0 警告、`cargo test` 15/15；`app replay` **250/250、
  fallback 0%**；`make test` **682 OK**（skipped 3 = e2e 门控）；e2e 3 案环境门控实跑 OK。

剩余：ticket:27 `sB3-recording`（按 D3 parity 已钉 Rust face，评估是否还需 web 层 replay
case；另 ticket:26 修复后建议将 e2e 三案纳入常规 CI 环境门控跑法）。

## ✅ ticket:27 `sB3-recording` 收口（2026-12-02）· sB3（task 5）全链完成

**评估结论 + 落地**：
1. **e2e 三案纳入常规门控跑法**：新 Makefile target `make test-e2e-capture`——cargo build →
   起 fake-ollama（55440，chat+embed 同端口）→ `ZKC_SB3_E2E=1` 跑
   `tests.test_web_capture_front.RustFrontE2ETest` 三案 → 收 fake；`ZKC_E2E_DSN` 可覆盖
   （本地缺省 zkc_metric_record）。CI **full job**（PG 已起）接线同 target
   （新增 dtolnay/rust-toolchain step）——本地与 CI 一套口径（mcp-gate/invariant 先例）。
   实跑 3/3 OK；make test 684 OK（+2 schema 断言）；replay 250/250（契约重编译后复证）。
2. **encoder 纳入 zkc_capture schema 暴露面**：成本评估 = 无 app-case 金标含 inputSchema、
   无契约 sha 闸 → 单点改 `contract_v1.json`（`encoder` object 可选属性 + 描述降级/主阀
   语义；`required` 仍 `["documents"]` 向后兼容，rust 侧 include_str 同源编译）。补 2 条
   断言（declared-optional / type-validated，走生产 `mcp_server.validate_arguments`）。
   **决定不补 encoder 供给的 replay case**：默认面 items 不暴露 embedding（parity），
   web_face 面带真实 uuid（D1 禁穿 stdout）——供给的可观察面 = web_face 字段 + DB 读回，
   由门控 e2e 钉住；replay 面无诚实钉法，不入册（如实记账，非缺口）。

**sB3（task 5）收口对账**：ticket 25/26/27/28 全 已完成；Open-2 选项 (ii) 落地——
Web ingest 面「代码能力 ≠ 生产接线」caveat **全清**（ADR-0022 §五/§七 对账待下一条
doc-only ADR 回写，含 sB2 转来的 encoder 延期项关闭）。

## 载体记账

- task 5；ticket:25 `sB3-open2-design`（external_hold = 本三决策点）→ 拍板后清 hold 置已完成；
  ticket:26 `sB3-web-wire`（待 25）→ ticket:27 `sB3-recording`、ticket:28 `sB3-encoder-supply`（待 26）。
