# R2 写面 Rust A-path 镜像（mark_read）

把 `mark_read` 从「Python-only oracle」补成与 `mark_reviewed`/`archive` 同族的 Rust 写面镜像，
消除 node 轻量派生写族在 A-path 上的不对称。

## 落地
- `node_save.rs::run_read`：严格照 `run_reviewed`——单 UPDATE `reading_state=state, version_seq+1`、
  `FOR pool`、无 `FOR UPDATE`/无历史/无 `tx_from` bump；**无幂等守卫**（区别于 archive，`--times N` 每次自增）。
- 分派：`run()` 允许列表 + match 臂加 `read`。
- `projection_tx`：仅 `mode=="read"` 时读 + 透出 `reading_state`（其余 mode 的 SQL/输出零变化 → 既有金标不扰动）。
- harness `zkc_node_save.py`：`--mode read` / `--state`，缺节点预检并入 reviewed 同款，投影 `read` 补字段。

## 可观察量与不变式锁定
- `reading_state` 非 `dump.sh` 列、`version_seq` 亦非 → effects = seed 基线；写入面唯一可观察处 = stdout 投影。
- `history_len` 恒 1 → 不写 `node_history`；`decay_score` 不变（0.95）→ 非 reviewed 复位语义；
  times=2 → version_seq 3 → 无幂等守卫。

## 验证
- 手工 A/B：harness vs rust 两案 stdout 逐字节相等。
- 录制库 `zkc_metric_record` 经迁移器补 `0012`。
- `app replay --case` 两案 PASS；全量 `app replay 250→252/252、fallback 0%`；既有金标 git 零 diff（仅 replay-report）。
- 未触碰 capture 金标 / `save()` 列清单（F-PARITY 护栏保持）。
