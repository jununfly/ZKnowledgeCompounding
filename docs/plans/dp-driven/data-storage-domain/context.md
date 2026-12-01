# sA2 · routing 双信号 merge（decision dict 出参化）

ADR-0021 切片 sA2。目标：把 `zkc.routing.route_text` 的「信号 A(LLM) × 信号 B(词法) × gate」
merge 三分支（track 落定 / vague 弃权 / unrouted）以 Rust A-path unit 复刻，provider 出参化——
LLM decision dict 与词法预测结果作为 unit 入参，provider 本体（Ollama HTTP / 采样 / tfidf 拟合）
不参与录制。`unit-routing`（TF-IDF 信号 B 原语）已在先收口。

## 契约源（生产 Python，不改）
- `src/zkc/routing.py:302` `route_text`：merge 主干。
- `src/zkc/routing.py:119-138` `DecisionRouter.predict`：decision dict → (track|None, conf)。
  track∈{static,dynamic,vague} 否则 None；conf=float 否则 0.0；obj 非 dict → (None,0.0)。
- `src/zkc/routing.py:270-285` `LexicalRouter.predict`：fitted→(track∈{static,dynamic}|None, best_sim)。
  `src/zkc/routing.py:169-268` fit/_calibrate_gate：gate 可 corpus-derived（≠ tuning CALIBRATED）。
- 分支（逐条对齐 route_text 行号）：
  - `:317-318` health 自动降级：llm_available=True 但 client.health()=False → 视作离线。
  - `:332-345` 离线：词法可提交→`lexical-only` / 否则→`abstain-offline`(VAGUE)。
  - `:348-354` 在线但 LLM vague/None/低置信→`abstain-llm`(VAGUE)。
  - `:358-365` 要求双信号且词法同意→`dual-agree`(conf=min)；`:366-372` 不一致/词法无法判定→`abstain-disagree`(VAGUE)。
  - `:374-380` 未要求双或无词法→`llm-only`(降级提交)。
- `VAGUE = "unrouted"`（routing.py:40）。RoutingResult 字段序即 JSON 契约序：
  track, confidence, llm_track, llm_conf, lexical_track, lexical_conf, source, aborted。

## 出参化后的 merge 入参（两侧同源）
decision(dict|null)、llm_available(bool)、client_healthy(bool)、llm_gate(float)、
lexical_present(bool)、lex_track(str|null)、lex_conf(float)、lex_gate(float)、
require_dual(bool)。`predict()` 解析是 glue，两侧都跑；词法预测(信号 B)按「已在先」以结果给定。

## 边界（byte parity 雷区，来自既有实跑经验）
- confidence 仅做 select/min，无算术重组 → 浮点原样透传；但 decision.confidence 若为整数须两侧
  统一按 float 呈现（Python float→json "1.0"；Rust f64→serde "1.0"）。
- `lexical_present` 与 `lex_track` 正交：present=false 走 llm-only；present=true 且 track=None 走
  abstain-disagree——两者不可合并成一个判据（否则丢分支）。
- decision=None / 非 dict / track 非法 → 视作 (None,0.0) → 在线走 abstain-llm。

## 先例
sA1 `unit-search-domain::merge`（cb8b11b）：Rust unit + `scripts/zkc_search.py --mode merge`
process-only harness 驱动未改生产 domain + kill switch `RUST_ANYTHING_UNIT_SEARCH_DOMAIN`
回退 harness + 3 app-case（both/degraded/no-encoder）双闸。sA2 同构，但 route_text 纯函数无 DB。
