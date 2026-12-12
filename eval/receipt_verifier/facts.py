# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Recompute desktop CSV facts independently. Verify signatures separately."""

import argparse
import csv
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path
import sys

CSV_LIMIT = 256 * 1024
CLAIM_LIMIT = 4096


def _number(text):
    """Return signed millionths and declared scale, or None for a text cell."""
    unsigned = text[1:] if text.startswith(("+", "-")) else text
    whole, point, fraction = unsigned.partition(".")
    if not unsigned.isascii() or not whole.isdigit() or len(whole) > 14:
        return None
    if point and (not fraction.isdigit() or len(fraction) > 6):
        return None
    magnitude = int(whole + fraction.ljust(6, "0"))
    return (-magnitude if text.startswith("-") else magnitude), len(fraction)


def _render(units, scale):
    whole, frac = divmod(abs(units), 1_000_000)
    sign = "-" if units < 0 else ""
    return sign + str(whole) + (("." + f"{frac:06d}"[:scale]) if scale else "")


def profile(source):
    if len(source) > CSV_LIMIT or b"\0" in source:
        raise ValueError("invalid input size or encoding")
    records = csv.reader(StringIO(source.decode("utf-8-sig"), newline=""), strict=True)
    width = len(next(records, []))
    if not 1 <= width <= 12:
        raise ValueError("invalid header")
    columns = [dict(blank=0, numeric=0, total=None) for _ in range(width)]
    sums, scales = [0] * width, [0] * width
    rows = 0
    for record in records:
        if not record:
            continue
        rows += 1
        if rows > 10000 or len(record) != width:
            raise ValueError("invalid table shape")
        for i, field in enumerate(record):
            value = field.strip()
            if not value:
                columns[i]["blank"] += 1
            elif (number := _number(value)) is not None:
                units, scale = number
                columns[i]["numeric"] += 1
                sums[i] += units
                scales[i] = max(scales[i], scale)
    if not rows:
        raise ValueError("missing data")
    for i, col in enumerate(columns):
        if col["numeric"] and rows == col["numeric"] + col["blank"]:
            col["total"] = _render(sums[i], scales[i])
    return dict(rows=rows, columns=columns)


def summary(table):
    lines = [f"CSV with header · {table['rows']} data rows\n"]
    for i, col in enumerate(table["columns"], 1):
        total = "" if col["total"] is None else f", sum {col['total']}"
        lines.append(f"Column {i} · {col['blank']} blank, {col['numeric']} numeric{total}\n")
    return "".join(lines).encode("utf-8")


def _unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate field")
    return obj


def check_facts(source, claim, *, profile_json=False):
    if len(claim) > CLAIM_LIMIT:
        raise ValueError("oversized claim")
    expected = profile(source)
    text = summary(expected)
    if profile_json:
        reported = json.loads(claim.decode("utf-8"), object_pairs_hook=_unique)
        # Typed comparison distinguishes a count of 1 from true or 1.0.
        matches = json.dumps(reported, sort_keys=True) == json.dumps(expected, sort_keys=True)
    else:
        matches = claim == text
    if not matches:
        raise ValueError("facts mismatch")
    return dict(facts_match=True, rows=expected["rows"], columns=len(expected["columns"]),
                source_sha256=sha256(source).hexdigest(), summary_sha256=sha256(text).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="original UTF-8 CSV with header")
    parser.add_argument("claim", type=Path, help="exact UTF-8 desktop summary with LF endings")
    parser.add_argument("--profile-json", action="store_true", help="check guest JSON instead")
    args = parser.parse_args()
    try:
        with args.source.open("rb") as data, args.claim.open("rb") as claim:
            result = check_facts(data.read(CSV_LIMIT + 1), claim.read(CLAIM_LIMIT + 1),
                                 profile_json=args.profile_json)
    except (OSError, ValueError, csv.Error, RecursionError):
        print(json.dumps(dict(facts_match=False)), file=sys.stderr)
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
