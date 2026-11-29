# Process summary

- destination: ZKC 纯 Rust 实现：rust-anything app replay 100% + gate 通过，原 Python 仅作参照
- is_complete: True

## Tasks

| id | name | status | completed_at |
| --- | --- | --- | --- |
| 0 | 决策门禁与基线固定 | 已完成 | 2026-11-29 14:59:02 |
| 1 | 首个低风险单元 port 证明 | 已完成 | 2026-11-29 14:59:02 |
| 2 | 核心 domain 与 repository 迁移 | 已完成 | 2026-11-29 14:59:02 |
| 3 | adapters（CLI/MCP/Web）迁移 | 已完成 | 2026-11-29 14:59:02 |
| 4 | app lift 与纯 Rust 收口 | 已完成 | 2026-11-29 14:59:02 |
| 5 | scripts/ 运维脚本迁移（含动态代码 blocker） | 已完成 | 2026-11-28 23:03:45 |

## Cross-plan blocks (§3.6 F2 商图边)

| edge_id | from (kind#id @ plan) | to (kind#id @ plan) |
| --- | --- | --- |
| 0 | ticket#0 @ 0 | ticket#6 @ 1 |
| 1 | ticket#3 @ 0 | ticket#6 @ 1 |
| 2 | ticket#4 @ 1 | ticket#6 @ 1 |
| 3 | ticket#5 @ 0 | ticket#6 @ 1 |
| 4 | ticket#2 @ 0 | ticket#5 @ 0 |
| 5 | ticket#0 @ 0 | ticket#7 @ 2 |
| 6 | ticket#6 @ 1 | ticket#8 @ 2 |
| 7 | ticket#7 @ 2 | ticket#8 @ 2 |
| 8 | ticket#1 @ 0 | ticket#9 @ 3 |
| 9 | ticket#8 @ 2 | ticket#9 @ 3 |
| 10 | ticket#5 @ 0 | ticket#10 @ 4 |
| 11 | ticket#8 @ 2 | ticket#10 @ 4 |
| 12 | ticket#9 @ 3 | ticket#11 @ 4 |
| 13 | ticket#10 @ 4 | ticket#11 @ 4 |
| 14 | ticket#11 @ 4 | ticket#12 @ 4 |
| 15 | ticket#8 @ 2 | ticket#13 @ 5 |
| 16 | ticket#17 @ 2 | ticket#16 @ 2 |
| 17 | ticket#18 @ 2 | ticket#16 @ 2 |
| 18 | ticket#19 @ 2 | ticket#16 @ 2 |
| 19 | ticket#16 @ 2 | ticket#8 @ 2 |
| 20 | ticket#17 @ 2 | ticket#20 @ 2 |
| 21 | ticket#18 @ 2 | ticket#20 @ 2 |
| 22 | ticket#19 @ 2 | ticket#20 @ 2 |
| 23 | ticket#21 @ 2 | ticket#8 @ 2 |
| 24 | ticket#21 @ 2 | ticket#22 @ 2 |
| 25 | ticket#23 @ 2 | ticket#8 @ 2 |
| 26 | ticket#24 @ 2 | ticket#8 @ 2 |
| 27 | ticket#25 @ 2 | ticket#8 @ 2 |
| 28 | ticket#26 @ 2 | ticket#8 @ 2 |
| 29 | ticket#27 @ 2 | ticket#8 @ 2 |
| 30 | ticket#28 @ 2 | ticket#8 @ 2 |
| 31 | ticket#29 @ 2 | ticket#8 @ 2 |
| 32 | ticket#30 @ 2 | ticket#8 @ 2 |
| 33 | ticket#31 @ 2 | ticket#8 @ 2 |
| 34 | ticket#32 @ 2 | ticket#8 @ 2 |
| 35 | ticket#33 @ 2 | ticket#8 @ 2 |
| 36 | ticket#34 @ 2 | ticket#8 @ 2 |
| 37 | ticket#35 @ 2 | ticket#8 @ 2 |
| 38 | ticket#36 @ 2 | ticket#8 @ 2 |
| 39 | ticket#37 @ 2 | ticket#8 @ 2 |
| 40 | ticket#38 @ 2 | ticket#8 @ 2 |
| 41 | ticket#39 @ 2 | ticket#8 @ 2 |
| 42 | ticket#49 @ 2 | ticket#50 @ 3 |
| 43 | ticket#49 @ 2 | ticket#51 @ 3 |
| 44 | ticket#49 @ 2 | ticket#53 @ 3 |
| 45 | ticket#47 @ 3 | ticket#53 @ 3 |
| 46 | ticket#50 @ 3 | ticket#52 @ 3 |
| 47 | ticket#51 @ 3 | ticket#52 @ 3 |
| 48 | ticket#49 @ 2 | ticket#47 @ 3 |
| 49 | ticket#54 @ 3 | ticket#53 @ 3 |

## Finding multi-membership (§3.4)

| finding_id | plans | status |
| --- | --- | --- |
| 0 | - | 已完成 |
| 1 | - | 已完成 |
| 2 | - | 已完成 |
| 3 | - | 已完成 |
| 4 | - | 已完成 |
| 5 | - | 已完成 |
| 6 | - | 已完成 |
| 7 | - | 已完成 |
| 8 | - | 已完成 |
| 9 | - | 已完成 |
| 10 | - | 已完成 |
| 11 | - | 已完成 |
| 12 | - | 已完成 |
| 13 | - | 已完成 |
| 14 | - | 已完成 |
| 15 | - | 已完成 |
| 16 | - | 已完成 |
| 17 | - | 已完成 |
| 18 | - | 已完成 |
| 19 | - | 已完成 |
| 20 | - | 已完成 |
| 21 | - | 已完成 |
| 22 | - | 已完成 |
| 23 | - | 已完成 |
| 24 | - | 已完成 |
| 25 | - | 已完成 |
| 26 | - | 已完成 |
| 27 | - | 已完成 |
| 28 | - | 已完成 |
| 29 | - | 已完成 |

## Ticket materialization (§7 Q1 derived_from_finding + parent_id + §2 ref)

| ticket_id | ref | derived_from_finding | parent_id | task_id | status |
| --- | --- | --- | --- | --- | --- |
| 0 | Q1 | - | - | 0 | 已完成 |
| 1 | Q2 | - | - | 0 | 已完成 |
| 2 | Q3 | - | - | 0 | 已完成 |
| 3 | Q4 | - | - | 0 | 已完成 |
| 4 | toolchain | - | - | 1 | 已完成 |
| 5 | baseline | - | - | 0 | 已完成 |
| 6 | Q4-slice | - | - | 1 | 已完成 |
| 7 | D37/D38 | - | - | 2 | 已完成 |
| 8 | D39 | - | - | 2 | 已完成 |
| 9 | D3/D4/D5/D40 | - | - | 3 | 已完成 |
| 10 | app-record | - | - | 4 | 已完成 |
| 11 | app-lift | - | - | 4 | 已完成 |
| 12 | docs | - | - | 4 | 已完成 |
| 13 | D2 | - | - | 5 | 已完成 |
| 14 | D39-slope | - | - | 2 | 已完成 |
| 15 | D39-boundary | - | - | 2 | 已完成 |
| 16 | pure-slices | 9 | 8 | 2 | 已完成 |
| 17 | transport-pure | 9 | 16 | 2 | 已完成 |
| 18 | context-pure | 9 | 16 | 2 | 已完成 |
| 19 | expiry-boundary | 9 | 16 | 2 | 已完成 |
| 20 | app-unit-wiring | 9 | 16 | 2 | 已完成 |
| 21 | scheduling-interval-math | 10 | 8 | 2 | 已完成 |
| 22 | scheduling-unit-wiring | 10 | 16 | 2 | 已完成 |
| 23 | faithfulness-rubric | 11 | 8 | 2 | 已完成 |
| 24 | faithfulness-unit-wiring | - | 8 | 2 | 已完成 |
| 25 | routing-tfidf | - | 8 | 2 | 已完成 |
| 26 | routing-unit-wiring | - | 8 | 2 | 已完成 |
| 27 | cross-source-count-citations | 13 | 8 | 2 | 已完成 |
| 28 | cross-source-unit-wiring | - | 8 | 2 | 已完成 |
| 29 | distill-parse-layer | 14 | 8 | 2 | 已完成 |
| 30 | distill-unit-wiring | - | 8 | 2 | 已完成 |
| 31 | r14-judgment | 15 | 8 | 2 | 已完成 |
| 32 | r14-unit-wiring | - | 8 | 2 | 已完成 |
| 33 | artifact-shaping | 16 | 8 | 2 | 已完成 |
| 34 | artifact-shaping-unit-wiring | - | 8 | 2 | 已完成 |
| 35 | injection-detection | 17 | 8 | 2 | 已完成 |
| 36 | injection-detection-unit-wiring | - | 8 | 2 | 已完成 |
| 37 | percentile-boundary | 18 | 8 | 2 | 已完成 |
| 38 | percentile-unit-wiring | - | 8 | 2 | 已完成 |
| 39 | operator-guard-boundary | 19 | 8 | 2 | 已完成 |
| 40 | operator-guard-unit-wiring | - | 8 | 2 | 已完成 |
| 41 | telemetry-validation-boundary | 20 | 8 | 2 | 已完成 |
| 42 | telemetry-validation-unit-wiring | - | 8 | 2 | 已完成 |
| 43 | schedule-render-boundary | 21 | 8 | 2 | 已完成 |
| 44 | schedule-render-unit-wiring | - | 8 | 2 | 已完成 |
| 45 | metrics-report-a-path | 22 | - | 4 | 已完成 |
| 46 | mcp-exposure | 25 | 9 | 3 | 已完成 |
| 47 | cli-parser | - | 9 | 3 | 已完成 |
| 48 | capture-profile | - | 9 | 3 | 已完成 |
| 49 | web-review-domain | 24 | 9 | 2 | 已完成 |
| 50 | mcp-handlers | - | 9 | 3 | 已完成 |
| 51 | mcp-capture-docs | - | 9 | 3 | 已完成 |
| 52 | mcp-wiring-door | - | 9 | 3 | 已完成 |
| 53 | cli-dispatch-door | - | 9 | 3 | 已完成 |
| 54 | cli-clap-port | 26 | 9 | 3 | 已完成 |

## Finding derivation (§3.5 形态② finding→finding / 形态③ finding→task)

| source_finding | target_kind | target_id |
| --- | --- | --- |
| 23 | finding | 28 |
| 26 | finding | 29 |
