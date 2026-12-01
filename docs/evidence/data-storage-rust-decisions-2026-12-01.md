# Data Storage 写面 Rust owner 化（ADR-0019）· DP 逐字决策归档

> 来源：dp-driven 载体 `docs/plans/dp-driven/data-storage-rust/`（2026-12-01 closeout 后物理删除）。
> 一次性取证归档（evidence），不作 proof/产品语义来源；语义结论权威 = ADR-0019 + `docs/architecture/ta-data-storage.md`。

# Data Storage 写面 Rust owner 化 — 过程态载体

来源：ADR-0019（accepted，2026-12-01）。Destination 已定，代码未迁；本载体跟踪逐片 cutover。
每片门在 ADR-0019 §四 DoD：app-replay 100% / fallback 0% + 不变式等价。
依赖序：共享连接池 → node 版本链 → {OCC 冲突, 轻量派生, 编排写}；迁移执行器/测试替身独立。

## tk0 完成（2026-12-01，agent qwenwork）
- 新增 `rust/app/src/db.rs`：共享 current-thread runtime + per-DSN `PgPool` 缓存（`max_connections(4)`，进程生命周期内不 close）。
- `search_sql.rs` 7 处 / `metrics_report.rs` 1 处 `max_connections(1)` 建池点改为 `db::acquire`；全部 `pool.close()` 移除；4 处 per-call runtime 构建收敛为 `db::block_on`（sqlx pool 绑定 runtime，池共享必须连 runtime 一起共享）。
- 验证：cargo build/test OK；`app replay` 199/199 fallback 0%（parity 未破）；`make test PY=.venv-zkc/bin/python` 671 OK（HEAD 7e8f518+改动，未提交）。

## tk1 完成（2026-12-01）
node 版本链写面 Rust A-path 落地：`rust/app/src/units/node_save.rs`（FOR UPDATE → node_history 快照
clock_timestamp() → OCC UPDATE version_seq+1/tx_from）+ 契约 harness `scripts/zkc_node_save.py`。
app replay 202/202、fallback 0%（+3 case：单次写 / times=2 链增长 / 缺节点 ValueError）；
cargo build/test OK；make test 671 OK。ADR-0019 §二 已记实施跟进；ta-data-storage Source map 已补。

## tk2 完成（2026-12-01）· OCC 冲突路径
- `scripts/zkc_node_save.py` 扩为三 mode（save/decay/interval），decay/interval 驱动生产 `update_decay`/`set_interval` 严格 OCC。
- Rust `node_save.rs` 新增 `decay`/`interval`：轻量路径（不写历史/不 bump tx_from）与事实路径（先快照、冲突回滚）复刻；冲突 = `ConcurrentModification` 字面错误 + 事务内投影（psycopg 同事务可见性）。
- 新增 4 case：decay-ok/conflict、interval-ok/conflict；关键不变式入 stdout 契约：轻量路径 history_len 不变、冲突时快照回滚（投影在事务内可见、进程退出即回滚）。
- 精度坑复现并对齐：decay_score 投影走 `::text`→f64（psycopg real→str→float 往返等价），否则 f32→f64 打出 0.949999988079071。
- 验证：`app replay` 202→206/206、fallback 0%；cargo OK；`make test` 671 OK。

## tk3 完成（2026-12-01）· 轻量派生二分不变式
- harness 增 mode reviewed/archive/embedding；Rust node_save.rs 增同名三 fn。
- mark_reviewed：last_reviewed_at+decay_score=0，无锁单 UPDATE；archive：archived_at IS NULL 幂等守卫（二次 no-op、version 不再自增，case --times 2 锁定）；set_embedding_column：列白名单 ValueError 字面（Python repr 单引号）+ FOR UPDATE + KeyError + 无 OCC 守卫。
- 不变式锁定：三者均不入 node_history、不 bump tx_from（stdout history_len + effects 联合可观察）。
- 语义对齐点：向量参数是 list[float]，文本须走 pg.py::_vec_to_sql 的 repr(float(x)) 形态（[9.0,1.0,0.0,…]）。
- 验证：app replay 206→212/212、fallback 0%；make test 671 OK。
- 备注：沙箱被幻影路径卡死期间，构建/录制/replay 改走宿主执行（用户批准），功能无影响。

## tk4 完成（2026-12-01）· 编排写
- 新单元 `unit-node-orchestrate`（`orchestrate.rs`）+ harness 三 mode：assembly（assemble_context+revert_assembly 组合）、audit、purge。
- 锁定的语义：scope 校验先于任何写（ValueError 无副作用）；context.produced_by→transform ON DELETE CASCADE ⇒ revert 级联删 context+members（before/after 计数投影）；审计行 node_id 无 FK；purge=裸 DELETE + FK CASCADE、缺节点静默 no-op；随机 UUID（transform/context/audit id）不穿 stdout 契约。
- 实现注意：sqlx 无 uuid feature ⇒ RETURNING id::text；context_scope 枚举列须 ::context_scope 显式 cast；JSON 键序须对齐 Python dict 插入序（serde_json preserve_order 已开）。
- 验证：app replay 212→216/216、fallback 0%；make test 671 OK。

## tk5 完成（2026-12-01）· 迁移执行器 benefit-gated 评估（判定：不翻 Rust）
- 评估结论：migrate.py **维持 Python owner**，触发 ADR-0019 §决策摘要 1 例外条款（留用非 Rust 收益足够高）。
- 证据：①离线工具（Makefile migrate/verify + 5 个测试脚手架 apply_all）非热路径，Rust 化双运行时收益为零；②R19 自研决策已关闭且有 tests/test_r19_guard.py 守卫；③migrate.py 是「唯一允许 docker exec psql」的 [implemented] 边界路径（ta-data-storage.md:25），sqlx 直连打破不变量 + 失 --single-transaction 语义 + CREATE DATABASE 时机仍须 docker exec；④sha256 闸门已由测试锁定。
- 文档回填：ADR-0019 §二迁移执行器条目判定关闭（翻案须新 ADR）；ta-data-storage.md 由 [planned] 转 [implemented] 判定记录。
- 无代码改动（doc-only 票）。

## tk6 完成（2026-12-01）· memory.py fake 判定（Human 拍板 (a)）
- 判定：`MemoryStorage` 保留为 Python 单测替身，不提供 Rust 侧 fake。
- 证据：memory.py 供 `get_storage("memory")` 无 DB 单测注入（test_repository/test_version_seq/test_p64_progress/test_faithfulness_ui 等）；Rust 侧可证性口径是「契约 harness + 真 PG 录制 case」（app-cases 216 个），fake 对 Rust 测试无职责；等价漂移风险被限定在 Python 单测替身内部，不跨运行时。
- 文档回填：ADR-0019 §五 memory.py 条目判定关闭。
