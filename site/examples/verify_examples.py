# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Read signed_examples output directly from a trusted process, then export private rows."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "eval" / "unsloth_bridge"))
from trajectory_exporter import export, verify_record


def require(condition):
    if not condition:
        raise ValueError("inconsistent arithmetic fixture")


def verify(stream, directory):
    public = stream.readline().strip()
    key = Ed25519PublicKey.from_public_bytes(bytes.fromhex(public))
    rows = []
    digests = set()
    for i, line in enumerate(stream):
        require(i < 32)
        pair = json.loads(line)
        record = pair["example"]
        data = verify_record(record, key)
        x, y = i + 2, 3 + (7 * i) % 19
        require(data["kind"] == "execution" and data["principal"] == "arithmetic")
        require(data["prompt"]["text"] == f"Return just the integer. What is {x} + {y}?")
        require(data["chosen"]["text"] == str(x + y))
        require(data["rejected"]["text"] == str(x + y + 1))
        negative = pair["refutation"]
        digest = bytes.fromhex(negative["body_hex"])
        require(negative["kind"] == 2 and len(digest) == 32 and negative["unix_ms"] > 0)
        key.verify(bytes.fromhex(negative["signature_hex"]), b"SwarmOS/receipt/v2" +
                   struct.pack(">BQQ", 2, negative["unix_ms"], 32) + digest)
        digests.update((digest, bytes.fromhex(record["receipt"]["body_hex"])))
        rows.append(json.dumps(record))
    require(len(rows) == 32 and len(digests) == 64)
    with TemporaryDirectory() as tmp:
        traces = Path(tmp) / "examples.jsonl"
        traces.write_text("\n".join(rows) + "\n", encoding="utf-8")
        counts = export(traces, directory, public)
    require(counts == {"sft": 32, "dpo": 32, "grpo": 32, "sharegpt": 32, "discarded": 0})
    return {"export": counts, "verified": len(rows), "refuted": len(rows),
            "dataset_sha256": {p.name: sha256(p.read_bytes()).hexdigest()
                               for p in sorted(directory.glob("*.jsonl"))}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="fresh private export directory")
    print(json.dumps(verify(sys.stdin, parser.parse_args().directory), indent=2))
