"""Combine measured routing pairs, online shift trials and the native report."""
import argparse
import hashlib
import json
from pathlib import Path
import re
from statistics import median

if __package__:
    from .aci_shift import run_benchmark
else:
    from aci_shift import run_benchmark


def summarize(report):
    rows = report["samples"]
    if len(rows) != 12 or len({row["prompt"] for row in rows}) != len(rows):
        raise ValueError("Expected one complete, distinct routing panel")
    if report["protocol"] not in ("sse", "ndjson"):
        raise ValueError("Unknown transport")
    for row in rows:
        for name in ("inference_ns", "unavailable_replay_ns", "input_tokens", "output_tokens"):
            if type(row[name]) is not int or row[name] <= 0:
                raise ValueError(f"Invalid {name}")
        if (type(row["exact_match"]) is not bool
                or not re.fullmatch("[0-9a-f]{64}", row["response_sha256"])
                or row["output_tokens"] > report["max_tokens"]):
            raise ValueError("Invalid result")
    return {
        **report, "pairs": len(rows), "exact_matches": sum(row["exact_match"] for row in rows),
        "median_local_ms": median(row["inference_ns"] for row in rows) / 1e6,
        "median_replay_ms": median(row["unavailable_replay_ns"] for row in rows) / 1e6,
        "method": "One live loopback completion per prompt followed by a forced HTTP 503 on "
                  "a separate loopback server and replay of the exact request. Each pair must "
                  "return identical text and usage. Latencies include transport and decoding. "
                  "Health probe and replay map creation excluded. Median averages central pair. "
                  "Trim surrounding whitespace for exact answers. No attempts discarded.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--routing", type=Path, required=True)
    parser.add_argument("--weights", type=Path, required=True)
    parser.add_argument("--runtime", required=True, help="Runtime revision and launch settings")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    base = json.loads(args.base.read_text(encoding="utf-8"))
    if base.get("mode") != "native" or not base.get("hidden_profile"):
        parser.error("Supply a measured native report with the paired profile evaluation")
    routing = summarize(json.loads(args.routing.read_text(encoding="utf-8")))
    digest = hashlib.sha256()
    with args.weights.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    routing.update(weights_sha256=digest.hexdigest(), runtime=args.runtime)
    base.update(local_routing=routing, aci_shift=run_benchmark())
    encoded = json.dumps(base, indent=2, allow_nan=False) + "\n"
    with args.output.open("x", encoding="utf-8", newline="\n") as dest:
        dest.write(encoded)


if __name__ == "__main__":
    main()
