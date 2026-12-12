# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Inspect a signed failed gallery. Never authorize the run or consume a challenge."""

import argparse
import json
from pathlib import Path
import sys

if __package__:
    from .verify import parse, Rejected, require, verify
else:
    from verify import parse, Rejected, require, verify


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("gallery", type=Path)
    cli.add_argument("--anchor", type=Path, required=True)
    cli.add_argument("--nonce", required=True)
    cli.add_argument("--plan-sha256", required=True)
    cli.add_argument("--candidates-sha256", required=True)
    args = cli.parse_args(argv)
    try:
        with args.anchor.open("rb") as source:
            raw = source.read(4097)
        require(len(raw) <= 4096, "anchor too large")
        anchor = parse(raw, {"v", "run", "public_key", "nonce", "final_hash", "count"})
        require(args.nonce == anchor["nonce"], "wrong challenge")
        with (args.gallery / "receipts.jsonl").open("rb") as stream:
            report = verify(stream, **anchor, gallery=args.gallery, gallery_retries=True,
                            candidates_sha256=args.candidates_sha256, plan_sha256=args.plan_sha256,
                            interrupted_gallery=True)
    except (OSError, Rejected) as exc:
        reason = str(exc) if isinstance(exc, Rejected) else "unable to read recording"
        print(json.dumps(dict(verified=False, chain_verified=False, reason=reason)), file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True))
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
