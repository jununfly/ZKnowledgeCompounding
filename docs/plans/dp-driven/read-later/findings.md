# read-later · findings（dp durable）

## F-D1 · R2 阅读状态：两态 vs 三态 + 入口（observation，待 zj）
三态（unread/read/studied）比两态（unread/read）多一个「细读」终点，但当前无「细读」的
可观测信号（浏览时长 / 显式标记）。入口：PRD 已定 Web 人环为主、CLI 可选。
建议默认：三态 + Web 主入口 + CLI `zkc read` 可选。external_hold = 待 zj 拍板。

## F-D2 · R1 详情端点对 archived 节点可见性（observation，待 zj）
墓碑（deleted_at）按 PRD→404 无争议。archived 仅退出调度/默认检索，「小概率按 id 仍可查」
符合 ZJ-CONTEXT「归档」定义。建议默认：archived 直取仍返回（附 archived 标记），仅墓碑 404。
external_hold = 待 zj 拍板（如接受默认即可）。

## F-D3 · R3 候选 cap 与向量近邻（observation，待 zj）
cap：建议默认 20。候选源：先纯时间序（static 未读优先 created_desc ∪ dynamic due），
向量近邻纳入属增强、默认关。external_hold = 待 zj 拍板（如接受默认即可）。

## F-PARITY · node 新列禁入 capture 双实现金标（guardrail，常驻）
`pg.py::save()` 的 node fresh-node INSERT 列清单与 Rust `capture_domain.rs` 逐字节镜像，
parity 由 `unit-capture` 录制 oracle 锁定。R2 新增 reading_state 列**必须**走「仅 DB 加列 +
DEFAULT + 轻量 UPDATE 单独维护」，**不得**进 INSERT/UPDATE SET 列清单，也不进 history() 显式
清单（同 embedding_4096）。违反将致 Rust 侧 replay 金标漂移。护栏：常驻，closeout 升决策记录。
