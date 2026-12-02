"""sB1b · 本地 fake-Ollama（ADR-0022 §五 Open-1(b) 约束① · cassette 钉法手段之一）。

只为 app-case 金标 / kill-switch 双证据提供**确定性** `/api/embed` 响应，不参与生产。
真 Ollama 的模型/采样非确定性不入库（0021 录制纪律）；这里返回固定 768 维向量：
`v[i] = i * 0.5`（0.0, 0.5, …, 383.5）——二进制可精确表示，Python/serde 最短 repr 一致，
跨 oracle 与 Rust A-path 逐字节等价。

    python3 scripts/fake_ollama.py --port 55434            # 默认 nomic 768
    python3 scripts/fake_ollama.py --port 55434 --dim 512   # 制造维度不符（故障注入）

只监听 127.0.0.1，no-proxy（与本票 transport 姿势一致）。批量：返回 `len(input)` 条向量。
"""
from __future__ import annotations

import argparse
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    dim = 768
    count = None  # None = 跟随 input 条数（happy）；置 int = 强制返回该条数（条数不符故障注入）
    lead = None   # 置 float = 返回 [lead, 1.0, 0.0, …]（对齐 seed vec()，复现 merge 候选）；None → [i*0.5 …]
    # sB2：/api/chat 决策面（capture 信号 A）。None = 该 fake 不提供 chat（打 chat 即 404 → 信号缺失）。
    chat_track = None    # "static" | "dynamic" | "vague"
    chat_conf = 0.9

    def _reply(self, code: int, obj: dict) -> None:
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:  # noqa: N802 (BaseHTTPRequestHandler API)
        # sB2：/api/tags 探活（routing.py:80-87 health 面）——恒 200（离线 case 直接不起 fake）。
        if self.path == "/api/tags":
            self._reply(200, {"models": [{"name": "fake"}]})
        else:
            self._reply(404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802 (BaseHTTPRequestHandler API)
        length = int(self.headers.get("Content-Length", "0") or "0")
        raw = self.rfile.read(length) if length else b""
        if self.path == "/api/chat":
            if self.chat_track is None:
                self._reply(404, {"error": "not found"})
                return
            body = json.dumps({"message": {"content": json.dumps({
                "track": self.chat_track,
                "confidence": self.chat_conf,
                "reason": "fake-sb2",
            }, ensure_ascii=False)}})
            self._reply(200, json.loads(body))
            return
        if self.path != "/api/embed":
            self._reply(404, {"error": "not found"})
            return
        try:
            payload = json.loads(raw or b"{}")
        except json.JSONDecodeError:
            self._reply(400, {"error": "bad json"})
            return
        inputs = payload.get("input") or []
        if not isinstance(inputs, list):
            inputs = [inputs]
        if self.lead is not None:
            # 对齐 seed `vec(dim, lead)=[lead,1.0,0…]` → mcp_query 走真实 transport 仍复现 merge 候选。
            vec = [float(self.lead), 1.0] + [0.0] * (self.dim - 2)
        else:
            vec = [i * 0.5 for i in range(self.dim)]
        n = self.count if self.count is not None else len(inputs)
        self._reply(200, {"embeddings": [list(vec) for _ in range(n)]})

    def log_message(self, *_args) -> None:  # 静音，避免污染 app-case stderr
        return


def main() -> None:
    ap = argparse.ArgumentParser(description="sB1b fake-Ollama (/api/embed, 确定性)")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=55434)
    ap.add_argument("--dim", type=int, default=768)
    ap.add_argument("--count", type=int, default=None,
                    help="强制返回该条数 embeddings（条数不符故障注入）；默认跟随 input")
    ap.add_argument("--lead", type=float, default=None,
                    help="返回 [lead,1.0,0…] 向量（对齐 seed vec()）；默认 [i*0.5 …]")
    ap.add_argument("--chat-track", default=None, choices=[None, "static", "dynamic", "vague"],
                    help="sB2：/api/chat 返回的 decision track；缺省不提供 chat 面")
    ap.add_argument("--chat-conf", type=float, default=0.9,
                    help="sB2：/api/chat decision confidence")
    args = ap.parse_args()
    Handler.dim = args.dim
    Handler.count = args.count
    Handler.lead = args.lead
    Handler.chat_track = args.chat_track
    Handler.chat_conf = args.chat_conf
    srv = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"fake-ollama on http://{args.host}:{args.port} dim={args.dim} count={args.count} "
          f"lead={args.lead} chat={args.chat_track}@{args.chat_conf}", flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
