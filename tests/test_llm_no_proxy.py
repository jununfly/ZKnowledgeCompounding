"""llm.py env-proxy 同治防漂移测试（余留清单 #1，随 sB2 routing.py 同治口径）。

Ollama 是 localhost 明文服务；`llm.ollama_chat` / `llm.ollama_reachable` 走
no-proxy opener（对齐 routing.py:57 sB2 同治）。若有人回退到裸
`urllib.request.urlopen`，env 代理（Clash 等）会让 localhost 调用挂起/失败
——本测试把 `http_proxy` 钉到死端口，两函数仍须直连成功，回退即失败。
"""
from __future__ import annotations

import json
import os
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from zkc import llm


class _FakeOllama(BaseHTTPRequestHandler):
    def do_GET(self):  # noqa: N802
        if self.path == "/api/tags":
            body = json.dumps({"models": []}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_error(404)

    def do_POST(self):  # noqa: N802
        if self.path == "/api/chat":
            length = int(self.headers.get("Content-Length", 0))
            self.rfile.read(length)
            body = json.dumps({"message": {"content": "hello"}}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_error(404)

    def log_message(self, *args):  # 静默
        pass


class TestLlmNoProxy(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), _FakeOllama)
        cls.port = cls.server.server_address[1]
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls._saved = {k: os.environ.get(k) for k in
                      ("http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY",
                       "all_proxy", "ALL_PROXY", "NO_PROXY", "no_proxy")}

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        for k, v in cls._saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    def _poison_proxy_env(self):
        dead = "http://127.0.0.1:1"  # 端口 1：必死的代理
        for k in ("http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY",
                  "all_proxy", "ALL_PROXY"):
            os.environ[k] = dead
        for k in ("NO_PROXY", "no_proxy"):
            os.environ.pop(k, None)

    def test_ollama_chat_bypasses_env_proxy(self):
        self._poison_proxy_env()
        out = llm.ollama_chat(f"http://127.0.0.1:{self.port}", "test-model", "hi")
        self.assertEqual(out, "hello")

    def test_ollama_reachable_bypasses_env_proxy(self):
        self._poison_proxy_env()
        self.assertTrue(llm.ollama_reachable(f"http://127.0.0.1:{self.port}"))

    def test_no_bare_urlopen_in_llm(self):
        # 结构性锁：ollama_chat / ollama_reachable 源码不得出现裸 urllib.request.urlopen
        #（必须走模块级 no-proxy _OPENER；否则 env 代理下 localhost 会挂起）。
        import inspect
        for fn in (llm.ollama_chat, llm.ollama_reachable):
            src = inspect.getsource(fn)
            self.assertNotIn("urllib.request.urlopen", src,
                             f"{fn.__name__} 回退到裸 urlopen（随 env 代理，禁）")
            self.assertIn("_OPENER.open", src)


if __name__ == "__main__":
    unittest.main()
