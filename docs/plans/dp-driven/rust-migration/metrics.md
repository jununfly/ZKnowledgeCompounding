# Metrics report (§9)

- destination: ZKC 纯 Rust 实现：rust-anything app replay 100% + gate 通过，原 Python 仅作参照
- is_complete: True
- events: 45 行 @ docs/plans/dp-driven/rust-migration/dp_driven.events.jsonl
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

- items checked: 85
- correct: True
