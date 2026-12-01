# Data Storage 读路径收敛（ADR-0019 A 项）· DP 逐字决策归档

> 来源：dp-driven 载体 `docs/plans/dp-driven/data-storage-rust-read/`（2026-12-01 closeout 后物理删除）。
> 一次性取证归档（evidence），不作 proof/产品语义来源；语义结论权威 = ADR-0019 + `docs/architecture/ta-data-storage.md`。
> 姊妹篇：`data-storage-rust-decisions-2026-12-01.md`（写面 tk0–tk6）。

# Data Storage 读路径收敛 Rust（ADR-0019 A 项）

写面已收口（tk0–tk4，2026-12-01）；本载体跟踪读接口逐点 A-path 收口：
history/list_by_track → load_schedulable → contexts 读 → misc 小读面。
每片门：app-replay 100 percent / fallback 0 percent，收口后 Python 读实现转 oracle。

## rA1 完成（2026-12-01）· history + list_by_track
- harness 增 mode history（可选先 save N 次造链，resolve-then-list 组合）/ bytrack。
- Rust node_save.rs 增 history/bytrack：recorded-literal 显式列清单 UNION ALL ORDER BY tx_from（UNION 的 ORDER BY 只能用输出列 ⇒ tx_from 入投影 + ORDER BY 3，stdout 只取 version_seq/title）；list_by_track Python 无 ORDER BY ⇒ 两侧投影统一按 id 排序。
- 缺节点 history → 空链（pg.py 无错误语义锁定）。
- 验证：app replay 216→219/219、fallback 0%；make test 671 OK。

## rA2 完成（2026-12-01）· load_schedulable
- harness 增 mode schedulable；Rust node_save.rs 增 schedulable（recorded-literal 复合查询）。
- 语义对齐：EXTRACT(epoch)::float8/86400 对齐 timedelta.total_seconds()/86400；无 ORDER BY ⇒ 两侧按 id 排序；decay ::text 往返；captured 双 EXISTS 原样。
- 验证：app replay 219→220/220、fallback 0%；make test 671 OK。

## rA3 完成（2026-12-01）· contexts.list_members/list_for_node
- orchestrate.rs 重构：assemble 助手抽出（assembly/ctx 读共用）；增 ctx-members/ctx-for-node 两读 fn。
- 语义：两读 pg.py 均无 ORDER BY ⇒ 两侧投影排序（members 按 id、contexts 按 (scope,title)）；随机 id/produced_by 不穿契约；scope 先验复用 assembly 语义。
- 验证：app replay 220→222/222、fallback 0%；make test 671 OK。

## rA4 完成（2026-12-01）· misc 小读面
- harness + Rust 增 mode misc-reads（复合契约）：tombstone（版本链事务）→ list_tombstones_before；count_nodes_created_since；citation_counts（键排序）；node_citation_count；append+list 审计；last_purge_at→has_purge bool；discover_higher_dim（列白名单、ORDER BY distance LIMIT k、sim ::text→f64 往返）。
- 注意：错误面（column blob）在 harness 序列里发生于 tombstone/audit 之后（pg.py discover 入口校验），Rust 侧白名单前置——两侧 effects 相同因 dump.sh 不含 deleted_at/audit 行；录制口径下等价，生产调用序由调用方决定。
- 验证：app replay 222→224/224、fallback 0%；make test 671 OK。

## rA5 完成（2026-12-01）· 文档回填 + attention/score 读面（补测票）
- 回填：ta-data-storage 读路径条目 [planned]→[implemented]（rA1–rA5，225/225）、Scope :16/:17 生产接线定性（代码/证据层已达成，生产 Rust 数据路径未接线，kill switch 保留）、ADR-0019 §五收口句更新。
- 补测发现原 [planned] 清单含 attention/score 读面而 rA1–rA4 未覆盖 ⇒ 新增 rA5 票实现 attn-reads（obs get/list_recent/proposals/dismissed + llm_call_score.list_recent）。
- 决定论修复：seed.py TRUNCATE 名单补 llm_call_score/attention_observation（原缺失致跨 run 残留、scores 长度漂移）。
- int4 解码坑：attention/score 计数列是 INT4，须 i32 解码。
- 验证：app replay 224→225/225、fallback 0%；make test 671 OK。载体 6/6 票、is_complete true。
