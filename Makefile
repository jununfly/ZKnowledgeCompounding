# ZKC Makefile — 本地开发入口
# 测试、服务、冷启动 dogfood 回归统一收口，避免每个人记不同的命令。

PY ?= python

# sB3 e2e 目标库（CI full job 用 zkc_dev：make test-e2e-capture ZKC_E2E_DSN=... 覆盖）
ZKC_E2E_DSN ?= postgresql://postgres:zkc@localhost:55433/zkc_metric_record

.PHONY: help setup db migrate verify test test-e2e-capture mcp-gate invariant serve dogfood dogfood-seed dogfood-drive

help:
	@echo "ZKC targets:"
	@echo "  make setup          安装 Python 依赖（requirements.txt）+ 本包 editable 安装（src 布局）"
	@echo "  make db             确保 Postgres 容器（zkc-spike-pg, :55433）在跑"
	@echo "  make migrate        应用全部待执行 schema 迁移"
	@echo "  make verify         校验已应用迁移 sha256 与磁盘一致"
	@echo "  make test           运行全量单测套件"
	@echo "  make test-e2e-capture  sB3 web capture 前门 e2e 三案（需 PG@55433 + rust 工具链，"
	@echo "  make mcp-gate       ADR-0004 §3.5 提示注入验收闸门（CI 独立 job 同源命令）"
	@echo "  make invariant      ADR-0005 rec-avoid 不变式谓词（CI 独立 job 同源命令）"
	@echo "  make serve          启动 web 服务（127.0.0.1:8000，PG 后端）"
	@echo "  make dogfood        冷启动验证：播种 + 驱动复审/收口，独立 PG 直查两锚落库"
	@echo "                      需先另开终端 make serve（drive 打 localhost:8000）"
	@echo "  make dogfood-seed   仅播种 4 条到期待复审节点（直写 PG，无需服务）"
	@echo "  make dogfood-drive  仅驱动复审标注 + 每日收口并验证（需服务在跑）"

test:
	$(PY) -m unittest discover -s tests

# sB3（ADR-0022 §五 Open-2 / ticket:27）：web capture Rust 前门 e2e 三案的一键编排——
# cargo build → 起 fake-ollama（chat@static0.9，同端口兼供 /api/embed）→ 环境门控
# （ZKC_SB3_E2E=1）跑 tests.test_web_capture_front.RustFrontE2ETest（encoder happy /
# encoder 死端口降级 / 离线兜底）→ 收 fake。前置：PG@55433 在跑（make db / make migrate）。
# CI 的 full job（PG 已起）调用同一 target，避免本地与 CI 两套口径。
test-e2e-capture:
	cd rust/app && cargo build --quiet
	$(PY) scripts/fake_ollama.py --port 55440 --chat-track static --chat-conf 0.9 >/dev/null 2>&1 & \
	fake_pid=$$!; \
	trap 'kill $$fake_pid 2>/dev/null' EXIT INT TERM; \
	sleep 1; \
	ZKC_SB3_E2E=1 \
	ZKC_PG_DSN=$(ZKC_E2E_DSN) \
	ZKC_OLLAMA_URL=http://127.0.0.1:55440 \
	$(PY) -m unittest tests.test_web_capture_front.RustFrontE2ETest -v

# ADR-0004 §3.5 提示注入 gate：三条断言 + 端到端 stdio 链路。
# CI 的 mcp-injection-gate job 调同一命令，避免本地与 CI 走两套口径。
mcp-gate:
	$(PY) -m unittest tests.test_mcp_injection_gate -v

# ADR-0005 rec-avoid 不变式谓词：两条机械断言，纯标准库只读。
# CI 的 invariant job 调同一命令，避免本地与 CI 走两套口径。
invariant:
	$(PY) scripts/check_invariant.py .

setup:
	$(PY) -m pip install -r requirements.txt
	$(PY) -m pip install -e .

db:
	@docker inspect -f '{{.State.Running}}' zkc-spike-pg 2>/dev/null | grep -q true \
		|| docker start zkc-spike-pg >/dev/null 2>&1 \
		|| (echo "容器不存在，首次请执行："; echo "  docker run -d --name zkc-spike-pg -p 55433:5432 -e POSTGRES_PASSWORD=zkc -e POSTGRES_USER=postgres -e POSTGRES_DB=zkc_dev pgvector/pgvector:pg16"; exit 1)
	@echo "zkc-spike-pg 已在运行 (:55433)"

migrate:
	$(PY) -m zkc.migrate upgrade

verify:
	$(PY) -m zkc.migrate verify

serve:
	$(PY) -m zkc.web

dogfood-seed:
	$(PY) scripts/dogfood_review_seed.py

dogfood-drive:
	$(PY) scripts/dogfood_review_drive.py

dogfood: dogfood-seed dogfood-drive
