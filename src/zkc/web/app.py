"""ZKC · 本地 web 捕获层（P2.1，遵循 ADR-0001：FastAPI + SSR，localhost:8000）。

本模块是 P2.1 的落地：极简捕获页 + POST /capture，直接复用已存在的
`zkc.ingest.ingest_with_routing`（P2.2/P2.3 已落地）。

离线优先由路由引擎的 health() 自动降级保证；另提供 ZKC_LLM_ENABLED 开关做显式离线。
P4.2 每日复审队列 UI 将复用同一 FastAPI 骨架（create_app 返回 app 可继续挂路由）。

依赖：fastapi / uvicorn（运行）；httpx（仅 TestClient 测试，可选）。
"""
from __future__ import annotations

import json
import os
import subprocess
from typing import Optional

from fastapi import FastAPI, Form
from fastapi.responses import HTMLResponse, JSONResponse

from zkc import routing, tuning
from zkc.ingest import ingest_with_routing
from zkc.routing import (
    DEFAULT_LEXICAL_CORPUS_PATH,
    DecisionRouter,
    LexicalRouter,
    OllamaClient,
    build_routers,  # noqa: F401  re-export from domain (finding 26)
)
from zkc.repository import get_storage
from zkc.web.review import register_review_routes
from zkc.web.metrics import register_metrics_routes
from zkc.web.browse import register_browse_routes
from zkc.web.taskqueue import register_taskqueue_routes

CAPTURE_HTML = """<!doctype html>
<html lang="zh">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>ZKC 快捕获</title>
<style>
  body { font-family: system-ui, -apple-system, "PingFang SC", sans-serif; max-width: 680px; margin: 2rem auto; padding: 0 1rem; color: #1a1a1a; }
  h1 { font-size: 1.4rem; }
  p.hint { color: #666; font-size: .9rem; }
  textarea { width: 100%; height: 160px; font: inherit; padding: .6rem; box-sizing: border-box; }
  button { margin-top: .6rem; padding: .5rem 1.2rem; font: inherit; cursor: pointer; }
  pre { background: #f4f4f5; padding: 1rem; white-space: pre-wrap; word-break: break-all; border-radius: 6px; }
  .vague { color: #b45309; }
</style>
</head>
<body>
<h1>ZKC · 快捕获</h1>
<p class="hint">粘贴一条想法 / 项目笔记。第一行作为标题，其余作为正文。系统自动分流（静态 / 动态）或转人工定轨。</p>
<form id="f">
  <textarea id="note" name="note" placeholder="例如：&#10;明天要开会讨论需求&#10;准备 Q3 路线图材料"></textarea>
  <br>
  <button type="submit">捕获</button>
</form>
<h3>结果</h3>
<pre id="out">（提交后显示分流结果）</pre>
<script>
  const f = document.getElementById('f');
  const out = document.getElementById('out');
  f.addEventListener('submit', async (e) => {
    e.preventDefault();
    const note = document.getElementById('note').value;
    try {
      const r = await fetch('/capture', {
        method: 'POST',
        headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
        body: 'note=' + encodeURIComponent(note),
      });
      const j = await r.json();
      if (j.vague) out.classList.add('vague'); else out.classList.remove('vague');
      out.textContent = JSON.stringify(j, null, 2);
    } catch (err) {
      out.textContent = '提交失败：' + err;
    }
  });
</script>
</body>
</html>
"""


def _split_note(note: str) -> tuple[str, Optional[str]]:
    """快捕获拆分：标题取首行，正文取余下内容（capture_note 与 Rust 前门共用）。"""
    note = (note or "").strip()
    if not note:
        raise ValueError("note 不能为空")
    parts = note.split("\n", 1)
    title = parts[0].strip() or note[:40]
    content = parts[1].strip() if len(parts) > 1 else None
    return title, content


# ---------------------------------------------------------------------------
# sB3（ADR-0022 §五 Open-2 选项 ii）：web capture 前门翻 Rust。
# `POST /capture` 的生产执行体 = Rust `capture_domain::run_capture`（与 MCP zkc_capture
# 共函数），经 subprocess `unit-capture capture --web_face`（真实 uuid + items 带
# RoutingResult 摘要字段）。kill-switch `RUST_ANYTHING_WEB_CAPTURE=off|original|0` →
# 退回 Python `ingest_with_routing`（0019 §四4 同款双退路）。
# 注入缝：显式注入 store / routers（测试）时恒走 Python 路径——注入对象 Rust 侧不可见。
RUST_CAPTURE_KILL_SWITCH = "RUST_ANYTHING_WEB_CAPTURE"
RUST_CAPTURE_BIN_ENV = "ZKC_RUST_CAPTURE_BIN"
RUST_CAPTURE_BIN_DEFAULT = "rust/app/target/debug/metrics-snapshot"


def rust_front_selected(
    *,
    store=None,
    decision_router: Optional[DecisionRouter] = None,
    lexical_router: Optional[LexicalRouter] = None,
) -> bool:
    """capture 前门选型（纯函数）：kill-switch off → False；注入缝 → False；
    DSN 缺失或二进制不存在 → False（自动退 Python，不硬失败）。"""
    if os.environ.get(RUST_CAPTURE_KILL_SWITCH, "").strip().lower() in ("off", "original", "0"):
        return False
    if store is not None or decision_router is not None or lexical_router is not None:
        return False
    if not os.environ.get("ZKC_PG_DSN"):
        return False
    return os.path.exists(os.environ.get(RUST_CAPTURE_BIN_ENV, RUST_CAPTURE_BIN_DEFAULT))


def capture_summary_from_rust(item: dict) -> dict:
    """adapter（纯函数）：Rust run_capture web_face item → web 摘要契约（capture_note 返回体）。"""
    return {
        "node_id": item["node_id"],
        "track": item["track"],
        "confidence": item["confidence"],
        "vague": item["vague"],
        "source": item["routing_source"],
        "aborted": item["aborted"],
        "llm_track": item["llm_track"],
        "lexical_track": item["lexical_track"],
        "lexical_gate": item["lexical_gate"],
        "lexical_gate_source": item["lexical_gate_source"],
    }


def rust_capture_note(
    note: str,
    *,
    base_url: str,
    corpus_path: Optional[str],
    encoder_cfg: Optional[dict] = None,
) -> dict:
    """Rust 前门：subprocess `unit-capture capture --web_face`，返回 web 摘要。

    执行体与 MCP zkc_capture 共函数（run_capture）；stdout 真实 uuid；失败（非零退出/
    非法输出）抛 RuntimeError，由 app 级 exception_handler 兜底成 500 JSON。
    `encoder_cfg`（sB3 ticket:28）：encoder 供给 opt-in（形状同 zkc_query 的 encoder
    对象）；缺省 None → embedding NULL（Python 现网行为）。
    """
    title, content = _split_note(note)
    argv = [{  # unit face 契约：`<fn> <json-array>`（mod.rs unit_args）——单个 object 包一层数组
        "documents": [{"title": title, "content": content}],
        "web_face": True,
        "base_url": base_url,
        **({"corpus": corpus_path} if corpus_path else {}),
        **({"encoder": encoder_cfg} if encoder_cfg else {}),
    }]
    bin_path = os.environ.get(RUST_CAPTURE_BIN_ENV, RUST_CAPTURE_BIN_DEFAULT)
    proc = subprocess.run(
        [bin_path, "unit-capture", "capture", json.dumps(argv)],
        capture_output=True, text=True, timeout=180,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"rust capture 前门失败: {proc.stderr.strip() or proc.stdout.strip()}")
    out = json.loads(proc.stdout)
    items = out.get("items") or []
    if not items:
        raise RuntimeError("rust capture 前门返回空 items")
    return capture_summary_from_rust(items[0])


def capture_note(
    note: str,
    *,
    store,
    decision_router: DecisionRouter,
    lexical_router: Optional[LexicalRouter] = None,
    llm_available: bool = True,
) -> dict:
    """捕获一条笔记：拆分标题/正文 → 调 ingest_with_routing → 返回分流结果摘要。

    纯函数（无 HTTP 依赖），便于脱离 web 栈单测。标题取首行，正文取余下内容。
    """
    title, content = _split_note(note)
    node, res = ingest_with_routing(
        title=title,
        content=content,
        text_for_routing=note,
        decision_router=decision_router,
        lexical_router=lexical_router,
        llm_available=llm_available,
        store=store,
    )
    return {
        "node_id": str(node.id),
        "track": res.track,
        "confidence": res.confidence,
        "vague": res.track == routing.VAGUE,
        "source": res.source,
        "aborted": res.aborted,
        "llm_track": res.llm_track,
        "lexical_track": res.lexical_track,
        "lexical_gate": (lexical_router.gate if lexical_router is not None else None),
        "lexical_gate_source": (lexical_router.gate_source if lexical_router is not None else None),
    }


def create_app(
    *,
    store=None,
    decision_router: Optional[DecisionRouter] = None,
    lexical_router: Optional[LexicalRouter] = None,
    llm_available: Optional[bool] = None,
    lexical_corpus_path: Optional[str] = None,
) -> FastAPI:
    """构造 FastAPI app。

    测试可注入 decision_router / lexical_router / store 以脱离 Ollama / PG。
    未注入时走 build_routers()（真实环境：Ollama + 可选词法语料）。
    """
    # sB3（Open-2 ii）：前门选型在 **build_routers 遮蔽前** 用原始入参拍定（否则 built
    # 路由会被误判成「注入缝」→ 恒 Python）。kill-switch / DSN / 二进制为进程级环境，
    # 启动期评估一次即可。
    use_rust_front = rust_front_selected(
        store=store, decision_router=decision_router, lexical_router=lexical_router,
    )

    if decision_router is None or lexical_router is None:
        built_dr, built_lr = build_routers(lexical_corpus_path)
        decision_router = decision_router or built_dr
        lexical_router = lexical_router or built_lr

    llm_on = llm_available if llm_available is not None else (
        os.environ.get("ZKC_LLM_ENABLED", "1") != "0"
    )

    # 共享 store：capture 与每日复审队列（P4.2）同一实例，避免双连接漂移。
    store_ = store or get_storage()

    app = FastAPI(title="ZKC 快捕获")

    # 异常守卫：pg 连接共享且「成功即 commit」，任一请求失败会把连接留成
    # aborted transaction（后续请求 InFailedSqlTransaction 连坐）。
    # 统一回滚兜底 + 返回 JSON（前端按 JSON 解析，纯文本 500 会报 SyntaxError）。
    @app.exception_handler(Exception)
    async def _rollback_guard(request, exc: Exception):
        rb = getattr(store_, "rollback", None)
        if callable(rb):
            rb()
        return JSONResponse(status_code=500, content={"detail": f"{type(exc).__name__}: {exc}"})

    @app.get("/", response_class=HTMLResponse)
    def capture_page() -> HTMLResponse:
        return HTMLResponse(CAPTURE_HTML)

    @app.post("/capture")
    def capture(note: str = Form(...)) -> dict:
        # sB3（Open-2 选项 ii）：生产执行体翻 Rust（与 MCP zkc_capture 共函数 run_capture）；
        # 选型已在 create_app 启动期拍定（use_rust_front，遮蔽前原始入参）；
        # kill-switch / 注入缝 / DSN 缺失 → Python ingest_with_routing（既有行为不变）。
        if use_rust_front:
            base_url = getattr(getattr(decision_router, "client", None), "base_url", None) \
                or routing.DEFAULT_OLLAMA_URL
            # sB3 ticket:28：encoder 供给 opt-in（env 阀，缺省关 → embedding NULL 现网行为）。
            encoder_cfg = None
            if os.environ.get("ZKC_CAPTURE_ENCODER", "").strip().lower() in ("1", "on", "true"):
                encoder_cfg = {
                    "base_url": os.environ.get("ZKC_ENCODER_URL")
                    or os.environ.get("ZKC_OLLAMA_URL")
                    or routing.DEFAULT_OLLAMA_URL,
                }
            return rust_capture_note(
                note, base_url=base_url, corpus_path=lexical_corpus_path,
                encoder_cfg=encoder_cfg,
            )
        return capture_note(
            note,
            store=store_,
            decision_router=decision_router,
            lexical_router=lexical_router,
            llm_available=llm_on,
        )

    @app.get("/tuning")
    def tuning_table() -> dict:
        """阈值唯一权威来源 + 来源标签（P1.4 ②）：展示值时必须同时显示 source。

        任何调用方 / UI 取阈值都应经此端点核对，禁止只报裸数字。
        """
        return {
            "note": "阈值唯一来源 = zkc.tuning；source ∈ placeholder/simulation/calibrated",
            "params": tuning.as_rows(),
        }

    # P4.2 每日复审队列 UI：挂载到同一 app（共享 store_）。
    register_review_routes(app, store_)

    # P5.2 复利度量面板：挂载到同一 app（共享 store_）。
    register_metrics_routes(app, store_)

    # P5.1 检索/复利产物浏览：挂载到同一 app（共享 store_）。
    register_browse_routes(app, store_)

    # 任务队列 UI：挂载到同一 app（共享 store_），并入 /review 顶部。
    register_taskqueue_routes(app, store_)

    return app
