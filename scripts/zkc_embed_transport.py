"""sB1b · `unit-encoder-transport` 的 Python oracle（kill-switch 退路 · 双证据）。

`RUST_ANYTHING_UNIT_ENCODER_TRANSPORT=original` 时，`mod.rs::harness_fallback` 调本脚本
（`--mode embed --text … --base-url … --model … --dim …`）。本脚本走**生产 `zkc.encoder`
（`encode_texts`，`/api/embed` no-proxy opener）**，把结果压成与 Rust A-path **同形同序**的契约：

    {"encoder_vector":[...] | null, "encoder_fail":str | null, "degraded":bool, "degrade_reason":str|null}

键序 = encoder_vector, encoder_fail, degraded, degrade_reason（serde Map 插入序，Rust 侧一致）。
happy / 条数 / 维度三类降级串与 Rust 逐字节等价；网络错误串按 ADR-0022 §五 约束③不主张等价
（Rust 侧发固定字面量，本 oracle 透传 `str(EncoderError)`）——该差异不在 ticket 16 金标内。

非生产 transport 入口，仅 process-only 契约 harness（与 zkc_query.py 同理）。
"""
from __future__ import annotations

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from zkc.encoder import EncoderError, encode_texts


def main() -> None:
    ap = argparse.ArgumentParser(description="sB1b encoder transport 契约（JSON）")
    ap.add_argument("--mode", default="embed", choices=["embed"])
    ap.add_argument("--text", required=True)
    ap.add_argument("--base-url", dest="base_url", default="http://localhost:11434")
    ap.add_argument("--model", default="nomic-embed-text")
    ap.add_argument("--dim", type=int, default=768)
    ap.add_argument("--timeout", type=float, default=60.0)
    args = ap.parse_args()

    try:
        vectors = encode_texts(
            [args.text], url=args.base_url, model=args.model,
            timeout=args.timeout, dim=args.dim,
        )
        out = {
            "encoder_vector": vectors[0],
            "encoder_fail": None,
            "degraded": False,
            "degrade_reason": None,
        }
    except EncoderError as e:
        msg = str(e)
        out = {
            "encoder_vector": None,
            "encoder_fail": msg,
            "degraded": True,
            "degrade_reason": msg,
        }

    print(json.dumps(out, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
