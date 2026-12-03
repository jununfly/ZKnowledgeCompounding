# Metrics report (§9)

- destination: domain 胶合层逐片转 Rust owner（ADR-0021 sA1-sA3）
- is_complete: True
- events: 7 行 @ docs/plans/dp-driven/data-storage-domain/dp_driven.events.jsonl
- calibration: **uncalibrated** — 测量方法已实现；阈值待 Project B 首份实跑数据校准（§9 exit condition 后半）

| Metric | Value | Unit | Seed target | Calibrated |
| --- | --- | --- | --- | --- |
| token_per_effort | - | tokens/session | —（§9 未决） | false |
| orchestration_rounds | 0 | count | —（§9 未决） | false |
| cohesion_hit_rate | - | % | ≥80.0 | false |
| reflow_correctness | 100.0 | % | =100.0 | false |
| settlement_trigger_rate | - | % | ≤10.0 | false |

## Cohesion evidence (§3.6 F3 / §4.2)

- optimizer-applied plans: —
- annotated: {'annotated': 0, 'kept': 0, 'split': 0, 'regrouped': 0}
- unannotated (excluded from denominator): —

## Reflow audit (§3.2 double-entry)

- items checked: 30
- correct: True
