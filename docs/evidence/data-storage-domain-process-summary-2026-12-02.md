# Process summary

- destination: domain 胶合层逐片转 Rust owner（ADR-0021 sA1-sA3）
- is_complete: True

## Tasks

| id | name | status | completed_at |
| --- | --- | --- | --- |
| 0 | sA2 routing 双信号 merge（decision dict 出参化） | 已完成 | 2026-12-02 16:33:57 |
| 1 | sA3 ingest_with_routing 全链（组合 sA1/sA2 + node/enqueue 新写 INSERT） | 已完成 | 2026-12-01 21:33:12 |
| 2 | ADR-0022 domain 胶合层 Destination 转 Rust | 已完成 | 2026-12-02 11:43:11 |
| 3 | sB1 · zkc_query 接线（Open-1 拍板 (b)；拆 sB1a/sB1b） | 已完成 | 2026-12-02 17:32:34 |
| 4 | sB2 capture 接线 + env-proxy 同治 | 已完成 | 2026-12-02 20:52:30 |
| 5 | sB3 · Web capture 入口处置（Open-2 拍板 + 接线） | 已完成 | 2026-12-02 21:54:20 |

## Cross-plan blocks (§3.6 F2 商图边)

| edge_id | from (kind#id @ plan) | to (kind#id @ plan) |
| --- | --- | --- |
| 0 | ticket#0 @ 0 | ticket#2 @ 0 |
| 1 | ticket#1 @ 0 | ticket#2 @ 0 |
| 2 | ticket#2 @ 0 | ticket#3 @ 0 |
| 3 | ticket#3 @ 0 | ticket#4 @ 0 |
| 4 | ticket#5 @ 1 | ticket#6 @ 1 |
| 5 | ticket#5 @ 1 | ticket#7 @ 1 |
| 6 | ticket#6 @ 1 | ticket#8 @ 1 |
| 7 | ticket#7 @ 1 | ticket#8 @ 1 |
| 8 | ticket#8 @ 1 | ticket#9 @ 1 |
| 9 | ticket#16 @ 3 | ticket#17 @ 3 |
| 10 | ticket#16 @ 3 | ticket#18 @ 3 |
| 11 | ticket#17 @ 3 | ticket#19 @ 3 |
| 12 | ticket#18 @ 3 | ticket#19 @ 3 |
| 13 | ticket#21 @ 4 | ticket#22 @ 4 |
| 14 | ticket#22 @ 4 | ticket#23 @ 4 |
| 15 | ticket#23 @ 4 | ticket#24 @ 4 |
| 16 | ticket#25 @ 5 | ticket#26 @ 5 |
| 17 | ticket#26 @ 5 | ticket#27 @ 5 |
| 18 | ticket#26 @ 5 | ticket#28 @ 5 |

## Finding multi-membership (§3.4)

| finding_id | plans | status |
| --- | --- | --- |
| 0 | - | 已完成 |

## Ticket materialization (§7 Q1 derived_from_finding + parent_id + §2 ref)

| ticket_id | ref | derived_from_finding | parent_id | task_id | status |
| --- | --- | --- | --- | --- | --- |
| 0 | tk0 | - | - | 0 | 已完成 |
| 1 | tk1 | - | - | 0 | 已完成 |
| 2 | tk2 | - | - | 0 | 已完成 |
| 3 | tk3 | - | - | 0 | 已完成 |
| 4 | tk4 | - | - | 0 | 已完成 |
| 5 | sA3-design | - | - | 1 | 已完成 |
| 6 | sA3-harness | - | - | 1 | 已完成 |
| 7 | sA3-rust-unit | - | - | 1 | 已完成 |
| 8 | sA3-cases | - | - | 1 | 已完成 |
| 9 | sA3-gate-docs | - | - | 1 | 已完成 |
| 10 | a22-draft | - | - | 2 | 已完成 |
| 11 | a22-accept-backfill | - | - | 2 | 已完成 |
| 12 | sB1-design | - | - | 3 | 已完成 |
| 13 | sB1a-impl | - | - | 3 | 已完成 |
| 14 | sB1a-gate | - | - | 3 | 已完成 |
| 15 | sB1b-transport-design | - | - | 3 | 已完成 |
| 16 | sB1b-transport | 0 | - | 3 | 已完成 |
| 17 | sB1b-degrade | 0 | - | 3 | 已完成 |
| 18 | sB1b-cassette | 0 | - | 3 | 已完成 |
| 19 | sB1b-wire | 0 | - | 3 | 已完成 |
| 20 | sB1c-encoder-schema | - | - | 3 | 已完成 |
| 21 | sB2a-routing-noproxy | - | - | 4 | 已完成 |
| 22 | sB2b-capture-wire | - | - | 4 | 已完成 |
| 23 | sB2c-cassette-e2e | - | - | 4 | 已完成 |
| 24 | sB2d-reconcile-closeout | - | - | 4 | 已完成 |
| 25 | sB3-open2-design | - | - | 5 | 已完成 |
| 26 | sB3-web-wire | - | - | 5 | 已完成 |
| 27 | sB3-recording | - | - | 5 | 已完成 |
| 28 | sB3-encoder-supply | - | - | 5 | 已完成 |

## Finding derivation (§3.5 形态② finding→finding / 形态③ finding→task)

| source_finding | target_kind | target_id |
| --- | --- | --- |
