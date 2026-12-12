# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

"""Turn signed, public SwarmOS resolutions into conversational training sets."""

import argparse
import json
import re
import struct
import unicodedata
from contextlib import ExitStack
from functools import lru_cache
from pathlib import Path
from tempfile import TemporaryDirectory

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
from jsonschema import Draft202012Validator


MAX_LINE = 16 * 1024 * 1024
DATASETS = ("sft", "sharegpt", "dpo", "grpo")
RECEIPT_KIND = {"execution": 1, "ast_merge": 1, "mus": 3}
# Defense in depth for mislabeled credentials and embedded chat control tokens.
SENSITIVE = re.compile(
    r"(?i)-----BEGIN [^-\n]*PRIVATE KEY-----|Bearer\s+\S+|"
    r"(?:password|passwd|secret|api[_ -]?key|token|authorization|private[_ -]?key)"
    r"""['"]?\s*[:=]\s*\S|://[^/\s:@]+:[^/\s@]+@|"""
    r"(?:AKIA|ASIA)[A-Z0-9]{16}|(?:gh[pousr]_|github_pat_|hf_|sk-|xox[baprs]-)[\w-]{8,}|"
    r"eyJ[\w-]+\.[\w-]+\.[\w-]+|<\|[^>\n]*\|>"
)


def require(condition):
    if not condition:
        raise ValueError("invalid or nonpublic trajectory")


def unique_object(items):
    obj = dict(items)
    require(len(obj) == len(items))
    return obj


def reject_nonfinite(_):
    raise ValueError("nonfinite JSON number")


def parse(text):
    require(isinstance(text, str))
    return json.loads(text, object_pairs_hook=unique_object, parse_constant=reject_nonfinite)


def unhex(value, size=None):
    require(isinstance(value, str) and re.fullmatch("[0-9a-f]+", value))
    require(size is None or len(value) == 2 * size)
    return bytes.fromhex(value)


@lru_cache(maxsize=1)
def claim_validator():
    path = Path(__file__).resolve().parents[2] / "contracts" / "claim_dag.schema.json"
    schema = json.loads(path.read_text(encoding="utf-8"))
    return Draft202012Validator({"$defs": schema["$defs"], "$ref": "#/$defs/request"})


def verify_record(record, key):
    require(isinstance(record, dict) and record.keys() == {"payload", "receipt", "attestation_hex"})
    receipt = record["receipt"]
    require(isinstance(receipt, dict) and receipt.keys() == {
        "kind", "unix_ms", "body_hex", "signature_hex"
    })
    kind, stamp = receipt["kind"], receipt["unix_ms"]
    require(type(kind) is int and kind in (1, 3))
    require(type(stamp) is int and 0 < stamp < 2**64)
    body = unhex(receipt["body_hex"], 32 if kind == 1 else None)
    signature = unhex(receipt["signature_hex"], 64)
    header = b"SwarmOS/receipt/v2" + struct.pack(">BQQ", kind, stamp, len(body))
    key.verify(signature, header + body)

    # The kernel signs the execution digest or graph, never the training text.
    payload = record["payload"]
    require(isinstance(payload, str))
    key.verify(unhex(record["attestation_hex"], 64),
               b"SwarmOS/training/v1" + signature + payload.encode("utf-8"))
    data = parse(payload)
    required = {"kind", "verified", "principal", "prompt", "chosen"}
    require(isinstance(data, dict) and required <= data.keys() <= (required | {"rejected"}))
    require(data["verified"] is True and isinstance(data["kind"], str))
    require(RECEIPT_KIND.get(data["kind"]) == kind)
    if kind == 3:
        require(claim_validator().is_valid(parse(body.decode("utf-8"))))
    return data


def public_text(span, principal):
    require(isinstance(span, dict) and span.keys() == {"text", "label"})
    require(span["label"] == {
        "principal": principal, "confidentiality": "public", "integrity": "trusted"
    })
    return clean_text(span["text"])


def clean_text(text):
    require(isinstance(text, str) and text.strip() and len(text.encode("utf-8")) <= 65536)
    require(all(c in "\r\n\t" or unicodedata.category(c) not in ("Cf", "Cc") for c in text))
    require(not SENSITIVE.search(unicodedata.normalize("NFKC", text)))
    return text


def examples(data):
    principal = data["principal"]
    require(isinstance(principal, str) and re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,127}", principal))
    prompt = public_text(data["prompt"], principal)
    chosen = public_text(data["chosen"], principal)
    user = {"role": "user", "content": prompt}
    answer = {"role": "assistant", "content": chosen}
    rows = {
        "sft": {"messages": [user, answer]},
        "sharegpt": {"conversations": [
            {"from": "human", "value": prompt}, {"from": "gpt", "value": chosen}
        ]},
        "grpo": {"prompt": [user], "ground_truth": chosen},
    }
    if "rejected" in data:
        rejected = public_text(data["rejected"], principal)
        require(unicodedata.normalize("NFKC", chosen.strip()) !=
                unicodedata.normalize("NFKC", rejected.strip()))
        rows["dpo"] = {"prompt": [user], "chosen": [answer],
                       "rejected": [{"role": "assistant", "content": rejected}]}
    return rows


def bounded_lines(source):
    while line := source.readline(MAX_LINE + 1):
        if len(line) > MAX_LINE:
            while line and not line.endswith(b"\n"):
                line = source.readline(MAX_LINE + 1)
            yield b""
        else:
            yield line


def export(source: Path, out: Path, public_key: str):
    key = Ed25519PublicKey.from_public_bytes(unhex(public_key, 32))
    if out.exists():
        raise FileExistsError("choose a fresh dataset directory")
    out.parent.mkdir(parents=True, exist_ok=True)
    counts = {name: 0 for name in (*DATASETS, "discarded")}
    seen = set()
    with TemporaryDirectory(dir=out.parent) as tmp:
        stage = Path(tmp) / "datasets"
        stage.mkdir(mode=0o700)
        with source.open("rb") as stream, ExitStack() as stack:
            files = {
                name: stack.enter_context((stage / f"{name}.jsonl").open("w", encoding="utf-8"))
                for name in DATASETS
            }
            for line in bounded_lines(stream):
                try:
                    record = parse(line.decode("utf-8"))
                    rows = examples(verify_record(record, key))
                    attestation = record["attestation_hex"]
                    require(attestation not in seen)
                    seen.add(attestation)
                except (InvalidSignature, ValueError, RecursionError):
                    counts["discarded"] += 1
                    continue
                for name, row in rows.items():
                    files[name].write(json.dumps(row, ensure_ascii=False) + "\n")
                    counts[name] += 1
        if counts["sft"]:
            stage.rename(out)
    return counts


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("traces", type=Path)
    parser.add_argument("--public-key", required=True, help="pinned Ed25519 key in lowercase hex")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        counts = export(args.traces, args.out, args.public_key)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(json.dumps(counts))
    return 0 if counts["sft"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
