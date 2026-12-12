# SPDX-License-Identifier: MIT
"""Read one bounded CSV from stdin. Only aggregate numbers may cross back."""
import csv
import io
import json
import os
import re
import sys
from decimal import Decimal


def profile(data):
    if len(data) > 262144 or b"\0" in data:
        raise ValueError("Size or encoding")
    rows = csv.reader(io.StringIO(data.decode("utf-8-sig"), newline=""), strict=True)
    header = next(rows)
    if not 1 <= len(header) <= 12:
        raise ValueError("Column count")
    stats = [dict(blank=0, numeric=0, total=Decimal(0)) for _ in header]
    count = 0
    for row in rows:
        if not row:
            continue
        if len(row) != len(header) or count >= 10000:
            raise ValueError("Table shape")
        count += 1
        for col, raw in zip(stats, row):
            value = raw.strip()
            if not value:
                col["blank"] += 1
            elif re.fullmatch(r"[+-]?[0-9]{1,14}(?:\.[0-9]{1,6})?", value):
                col["numeric"] += 1
                col["total"] += Decimal(value)
    if not count:
        raise ValueError("Empty table")
    for col in stats:
        full = col["numeric"] and col["numeric"] + col["blank"] == count
        col["total"] = format(col["total"], "f") if full else None
    return dict(rows=count, columns=stats)


if __name__ == "__main__":
    if os.getuid() == 0 or os.path.exists("/mnt/c") or os.path.exists("/mnt/wslg"):
        raise RuntimeError("Invalid reader boundary")
    print(json.dumps(profile(sys.stdin.buffer.read(262145))))
