---
doc-kind: adr
authority: historical
status: accepted
---
# ADR-0019 · Data Storage 访问写面默认 owner 转 Rust（收窄并局部取代 ADR-0018 的 Destination）

日期：2026-12-01
状态：已接受（zj 2026-12-01 拍板：Data Storage 访问层默认以 Rust 为 owner，仅当「留用非 Rust 的收益足够高」时例外）

## 决策摘要（现行权威）

1. **Data Storage 访问层的默认实现语言翻正为 Rust**：除「留用非 Rust 收益足够高」的部件外，对同一 PostgreSQL + pgvector 载体的读写访问一律以 Rust sqlx 为目标 owner。`src/zkc/repository/pg.py` 就此从「生产 owner」退为「未迁部分的现网实现 + 录制期 oracle」。
2. **物理载体不变**：表结构、`0001`–`0011` 迁移、双时态（`valid_from/valid_to` + `tx_from/tx_to`）版本链语义、embedding 双列、OCC `version_seq` 均不改。改的是 owner 语言，不是数据模型。schema 是两套实现共同且唯一的真相源（与 ADR-0018「schema 为唯一真相」一致）。
3. **取代范围**：本 ADR **仅**就「确定性 SQL 访问写面」的 Destination 局部收窄 ADR-0018 的「Rust 前门 + Python domain 委托、双运行为既定成本」口径。ADR-0018 其余边界（domain 逻辑 `search`/`ingest`/`routing` 因 LLM/embedding 非确定性缝留 Python、CLI 语法 `size` 已由 ADR-0020 判定不翻案）继续有效，本 ADR 不触及。
4. **翻正的前提是逐片证据门**：Destination 的接受 ≠ 代码已迁。每一写片 cutover 须满足 §四 DoD（app-replay 100% / fallback 0%，且不变式等价），在此之前该写面仍由 Python 拥有。

## 一、为什么 Data Storage 写面可 Rust-first（边界定性）

ADR-0018 §一 把迁移边界分四类。Data Storage 写面落在 **「Q5 dataclass/Storage」类——黑盒可证（A 路径）**，与「工具编码」类（`search`/`ingest`/`routing`，因 LLM/embedding 非确定性缝**不可**仅凭代价翻案）是不同类：

- node 写路径（`save`/`tombstone`/`restore`/`hard_delete`/`update_decay`/`mark_reviewed`/`archive` + `record_transform`/`assemble_context`/`revert_assembly`/`purge_node`/`append_deletion_audit`）是**确定性 SQL 事务**，不含 LLM/embedding 计算。非确定性发生在「算出要写什么值」（routing/embedding 的 domain 层），不在「把值写进列」这一层。因此写面没有 ADR-0018 §五 Q4 依赖的「可固化录制缝」前置——SQL 输入输出天然可字节固化对照。
- 结论：写面 Rust 化的可证性与读面同源，靠 `app replay` 录制 oracle 钉等价，不引入自证风险。这正是本 ADR 能把 owner 翻正、而 0018 不能对 domain 函数翻正的根本差异。

## 二、证据（已证 / 未证，分区明示）

**已证（读面 + 一处写面先例）：**

- Rust sqlx 读 A-path 已逐点 app-replay 收口：structured search（`a7f8d58`）、`search_by_embedding` pgvector（`73a35ff`）、`zkc_query` payload（`10e06b1`）、`review_queue_list`（`aa400fa`）、`scheduler_due`（`bffabd8`），均标 app-replay verified。
- **写面 A-path 已有先例**：`zkc_review_queue_resolve` 的 sqlx 写路径（`802481a`，app-replay verified）——Rust 侧 `search_sql.rs::run_resolve`/`resolve_raw` 复刻 `handlers.py` 的 injection guard → UUID membership → `UPDATE review_queue SET resolved=true`（`rust/app/src/units/search_sql.rs:355`、`:416`）。**这证明「Rust 直写同一 PG 载体并黑盒证等价」在工程上成立**，是本决策的关键降险证据。
- `metrics_report` A-path 11/11、`app replay` 199/199、fallback 0%（ADR-0018 §四）。decay `real` float32 跨语言精度坑已由 `::numeric` 统一处置（`metrics_report.rs:55`、`search_sql.rs:22`）。

**未证 / 前置门槛（写面 owner 化尚缺）：**

- **node 版本链写面**：`pg.py:85 _locked_snapshot` 是**多语句事务**——`SELECT … FOR UPDATE`（`pg.py:88`）→ `INSERT INTO node_history … clock_timestamp()`（`pg.py:95/103`）→ `UPDATE node … version_seq+1, tx_from=clock_timestamp() WHERE id AND version_seq=%(expect)s`（`pg.py:167–169`）。`review_queue resolve` 只是单行 `UPDATE`，**不构成版本链写的先例**。Rust 侧对 `node_history`、`FOR UPDATE`、`version_seq`、`clock_timestamp` **零实现**（全仓 grep 无命中）。
  - **实施跟进（2026-12-01，tk1）**：版本链写面已有首个 Rust A-path——`rust/app/src/units/node_save.rs` 复刻 `save` 更新分支的 `FOR UPDATE → node_history 快照 → OCC UPDATE` 多语句事务，契约 harness `scripts/zkc_node_save.py`（驱动生产 `PgNodeRepository.save`）。app-replay **202/202、fallback 0%**（新增 3 case：单次写、链增长 times=2、缺节点错误路径）。`tombstone`/`restore` 走同一 `save` 版本链路径（随之覆盖）；`hard_delete` 随 tk4 purge 落地。
- **OCC 冲突路径**：~~未证~~ → **已收口（tk2，2026-12-01）**：`update_decay`（轻量：不写历史/不 bump `tx_from`）与 `set_interval`（事实：先快照、冲突回滚）的严格 OCC Rust 复刻落地（`node_save.rs` decay/interval），`ConcurrentModification` 字面等价 + 冲突回滚快照由 4 个录制 case 锁定；`app replay` 202→**206/206、fallback 0%**（`make test` 671 OK）。`save` 分支的悲观锁 `WHERE version_seq=expect` 恒命中语义随 tk1 保留。
- **轻量派生更新不变式**：~~须作为等价不变式在 Rust 侧复现并被 case 锁定~~ → **已收口（tk2+tk3，2026-12-01）**：`update_decay`（tk2）与 `mark_reviewed`（decay_score=0 复位）/`archive`（`archived_at IS NULL` 幂等守卫，二次调用不再自增）/`set_embedding_column`（列白名单 + 无 OCC 守卫，tk3）的轻量路径 Rust 复刻落地（`node_save.rs` reviewed/archive/embedding），「不 bump `tx_from`、不写 `node_history`、仅自增 `version_seq`」由 stdout `history_len` 投影 + effects 联合锁定；`app replay` 202→**212/212、fallback 0%**（`make test` 671 OK）。embedding 向量文本须走 `_vec_to_sql` 的 `repr(float(x))` 形态（`9.0` 非裸 `9`）。
  - **read-later R2 跟进（2026-12-04）**：`mark_read`（`node_save.rs::run_read` + harness `--mode read`）按同一轻量范式落地——`reading_state=state`、`version_seq+1`、不写历史/不 bump `tx_from`、**无幂等守卫**（区别于 `archive`，`--times 2` 每次都自增）。该列非 `dump.sh` 列，写入面经 `--mode read` 的 stdout 投影 `reading_state` 透出锁定（同 `history_len` 属 stdout-only 可观察量）；`app replay` 250→**252/252、fallback 0%**，既有金标零重录。**capture 金标不受染**：R2 新列仍不入 `save()` 列清单 / `node_history`（F-PARITY 护栏不变）。
- **编排写**：~~目前无 Rust 实现~~ → **已收口（tk4，2026-12-01）**：`assemble_context`+`revert_assembly`（scope 先验后写；`produced_by` 对 transform 的 ON DELETE CASCADE 级联语义由 before/after 计数投影锁定）、`append_deletion_audit`（node_id 无 FK）、`purge_node`→`hard_delete`（裸 DELETE + FK CASCADE、缺节点静默 no-op）Rust 复刻落地（`orchestrate.rs`，新单元 `unit-node-orchestrate`）；随机 UUID 不穿 stdout 契约（计数投影）。`record_transform` 作为 assembly 内部语句一并覆盖（参数 Json→jsonb）。`app replay` 212→**216/216、fallback 0%**（`make test` 671 OK）。
- **连接模型**：Rust 各函数每次建 `PgPoolOptions::max_connections(1)` 单连接池、用完 `close()`（`search_sql.rs:37` 等），**不支持跨语句事务复用连接**，无法承载版本链写；owner 化前须换成共享 `PgPool`（对应 `connection.py` 的角色）。
- **迁移执行器**：~~默认为 Rust 目标但不强制~~ → **判定关闭（tk5，2026-12-01）：维持 Python owner**，触发本 ADR §决策摘要 1 的例外条款（留用非 Rust 收益足够高）：①离线工具非热路径，Rust 化双运行时收益为零；②R19 自研决策（架构第一性「依赖最少」）有 `tests/test_r19_guard.py` 守卫；③它是「唯一允许 `docker exec psql`」的 [implemented] 边界路径（`ta-data-storage.md`），sqlx 直连会打破该不变量、失去 `psql --single-transaction` 语义，且 `CREATE DATABASE` 时机仍须 docker exec。翻案须新 ADR。

## 三、技术损益

| 项 | 收益 | 负债 |
|---|---|---|
| 写面 owner 转 Rust | 消除 Data Storage 热写路径的 Python 生产依赖，缩减双运行时主体中**可证**的那一段；前门与 domain 共用同一 Rust 进程写库 | 新增 Rust 事务性写维护（版本链、OCC、连接池）；录制期仍须保 Python oracle；**短期扩面**——在收口前多出一批未证 A-path slice，净负债先升后降 |
| 写面留 Python（0018 原口径） | 无新增迁移工作 | Data Storage 写面永久双运行时；与用户「Rust 默认」定调不符 |

**关键判断**：可证性边界（§一）决定「翻哪一段」。本 ADR 只翻**确定性 SQL 写面**（可证、降双运行时），不翻 domain 计算（不可仅凭代价翻案）。这是与 ADR-0018 的分工，不是冲突。

## 四、落地门槛（每写片 cutover 的 Definition of Done）

1. 录制 Python 原实现的 app-cases，覆盖 happy path + **OCC 冲突** + **版本链快照**（含轻量派生 vs 事实变更二分）；
2. `app replay` 达 **100% / fallback 0%**（对齐 ADR-0018 交付判据）；
3. 不变式等价锁定：双时态版本链、`被阻塞`类派生不入历史、`clock_timestamp()` 提交序单调、embedding 列白名单；
4. 该写片切 owner 前保留 kill switch（`RUST_ANYTHING_UNIT_<unit>=original`）与 DSN 缺失回落 Python 两条退路，稳定后再评估移除。
   **移除评估（D 项，2026-12-01）：判定不移除，退路已由「虚设」补齐为「真实」**——
   - 评估发现的缺口：tk1–tk4 写面单元的分派臂原无 env kill switch，且 DSN 缺失回落走 `original::run`（录制的 `metrics_snapshot.py` 命令），对 unit argv 会 argparse 报错——两条退路在分派层均不生效。已修复：`RUST_ANYTHING_UNIT_NODE_SAVE/NODE_ORCHESTRATE=original` 与 DSN 缺失均路由到 Python 契约 harness `scripts/zkc_node_save.py`（JSON 键 → kebab flag 1:1 映射；解释器解析 = 仓内 `.venv-zkc`，`RUST_ANYTHING_PYTHON` 可覆盖），kill switch 回退输出与 harness 直跑**字节等价**（decay/purge 实测）。
   - 不移除的依据：生产接线尚未发生（ADR-0018 §三「代码能力 ≠ 生产接线」caveat，`src/zkc/**` 仍是现行生产实现）——切流前回退路径是唯一运行时保险；且 `rust-anything 5.0.0` 实测无 `lift` 子命令（实际为 `enable`/`disable`），ADR-0018 §三「`app lift` 未执行」按现工具语义即 `enable` 未执行，口径不变。
   - 移除触发器（可检验）：生产 Rust 数据路径持续运行 ≥30 天且 ① `RUST_ANYTHING_FALLBACK_LOG` 零新增、② 每周 replay/CI 全绿、③ 无 kill switch 人工触发记录——三者齐备后可由运维侧提新 ADR 移除（或转为 shadow 对照）。

## 五、诚实边界（本 ADR 不冒充的事）

- 本 ADR **定 Destination，不代表代码已迁——但逐片实施已于 2026-12-01 收口**：node 版本链（tk1）、OCC 冲突（tk2）、轻量派生（tk3）、编排写（tk4）均按 §四 DoD 落地（`app replay` 216/216、fallback 0%）；连接模型随 tk0 共享 `PgPool` 收口；迁移执行器经 tk5 判定维持 Python（见下）；`memory.py` fake 经 tk6 判定为方案 (a)。**读路径收敛亦已于同日收口（载体 data-storage-rust-read，rA1–rA5：history/bytrack/load_schedulable/contexts 读/misc 读面/attention+score 读面，`app replay` 216→225/225、fallback 0%，含 seed TRUNCATE 决定论修复）**；仍留 Python 的仅 domain 逻辑（ADR-0018 边界不变）。逐字纪要见 `docs/evidence/data-storage-rust-decisions-2026-12-01.md`。
- ADR-0018 的 domain 边界不变：`search`/`ingest`/`routing` 的**非 SQL domain 逻辑**因 LLM/embedding 非确定性缝仍留 Python，须先有可固化录制缝；本 ADR 不以其「可证性」类推 domain。
- `memory.py` 无 DB fake：~~开放项，须 Human 定夺~~ → **判定关闭（tk6，2026-12-01，Human 拍板 (a)）**：`MemoryStorage` 保留为 **Python 单测替身**（`get_storage("memory")`，供 `test_repository`/`test_version_seq`/`test_p64_progress`/`test_faithfulness_ui` 等无 DB 单测注入使用），不提供 Rust 侧等价 fake。理由：Rust 侧的可证性口径是「契约 harness + 真 PG 录制 case」（app-cases 已 216 个），fake 对 Rust 测试无职责；「接口等价」漂移风险被限定在 Python 单测替身内部，不跨运行时。
- 迁移执行器、`size` 启发式等 benefit-gated 部件，「默认列 Rust」但落地与否按收益判定，不默认翻案。

## 六、与 ADR-0018 的关系（取代范围明示）

- **本 ADR 取代**：ADR-0018 中「Data Storage 确定性 SQL 写面属于『永久留 Python』双运行时成本」这一含义（§决策摘要 3 在存储写面范围内失效）。
- **ADR-0018 继续有效**：前门 + 回退 + 「录制期 Python 原实现为唯一 oracle」不变式；domain 逻辑边界分类学（§一 后三类）；CLI `size` 已由 ADR-0020 判定不翻案；§五 Q2=C Web 层退迁移范围。
- 落地方向记录于 [`docs/architecture/ta-data-storage.md`](../architecture/ta-data-storage.md)「目标架构（[planned]）」节，该节须与本 ADR 同步；页面 `[planned]` 不等于写面已 owner 化。

## 验证证据（决策时点）

- 读面 + 一处写面 app-replay verified 提交：`a7f8d58`/`73a35ff`/`10e06b1`/`aa400fa`/`bffabd8`/`802481a`；metrics A-path 11/11、`app replay` 199/199 fallback 0%（ADR-0018 §四）。
- Rust 无 node 写/版本链：全仓 `rust/app/src`（除 `target/`）对 `node_history`/`INSERT INTO public.node`/`FOR UPDATE`/`version_seq`/`clock_timestamp` grep 零命中，仅 `search_sql.rs:355`/`:416` 的 `review_queue` UPDATE 为写。
- `make test PY=.venv-zkc/bin/python`：**671 tests OK**（本 ADR 决策会话于 HEAD `7e8f518` 实跑复证，`Ran 671 tests in ~28s / OK`；与 ADR-0018 §四收口时点一致。本 ADR 为 doc-only，未改源码）。
