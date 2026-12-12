# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Build a standalone, offline browser exercise from the reviewed MCP run."""

import argparse
from io import BytesIO
import json
from pathlib import Path

if __package__:
    from .mcp21 import digest, load, read
    from .verify import Rejected, require, verify
else:
    from mcp21 import digest, load, read
    from verify import Rejected, require, verify


def build(source, target):
    anchor = load(read(source, "run/anchor.json"))
    responses = load(read(source, "pin.json"))["responses"]
    stream = read(source, "run/receipts.jsonl")
    require(digest(stream) == "a4dfe79dff0348beb44918ca8f615eca7f436bdae5b36a54e89922b942727d54",
            "unexpected replay bytes")
    verify(BytesIO(stream), **anchor)
    capture = dict(anchor=anchor, receipts=[load(row) for row in stream.splitlines()], responses=responses)
    assets = Path(__file__).with_name("relay")
    section = (assets / "relay.html").read_text(encoding="utf-8")
    target.mkdir()
    for name in ("relay.js", "relay.css"):
        (target / name).write_bytes((assets / name).read_bytes())
    script = "// SPDX-License-Identifier: MIT\nconst recordedRouting = "
    (target / "capture.js").write_bytes((script + json.dumps(capture, separators=(",", ":")) + ";\n").encode())
    page = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self'; style-src 'self'">
<title>SwarmOS / Reply verification</title>
<link rel="stylesheet" href="relay.css">
<script defer src="capture.js"></script>
<script defer src="relay.js"></script>
</head>
<body class="relayOnly"><main>
""" + section + "</main></body></html>\n"
    (target / "index.html").write_bytes(page.encode())


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path, help="reviewed mcp21 fixture directory")
    cli.add_argument("target", type=Path, help="new directory to create")
    options = cli.parse_args()
    try:
        build(options.source, options.target)
    except (Rejected, OSError) as exc:
        cli.exit(1, f"Cannot build replay: {exc}\n")
