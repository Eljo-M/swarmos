# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Recompute Table.tsv and Checks.txt from a CSV. This checks content only."""

import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import stat
import sys

if __package__:
    from .facts import CSV_LIMIT, profile
else:
    from facts import CSV_LIMIT, profile


def _render(table):
    rows, checks = [], []
    for i, column in enumerate(table["columns"], 1):
        blank = column["blank"]
        total = column["total"] or ""
        rows.append(f"{i}\t{blank}\t{column['numeric']}\t{total}")
        status = f"{blank} blank" if blank else "complete"
        checks.append(f"Column {i}: {status}")
    # Only the grid is sorted. Both windows save UTF-8 without BOM or final LF.
    grid = "column\tblank\tnumeric\tsum\n" + "\n".join(reversed(rows))
    return grid.encode("utf-8"), "\n".join(checks).encode("utf-8")


def project_files(source):
    """Return expected Table.tsv and Checks.txt bytes in that order."""
    return _render(profile(source))


def check_table(source, tsv, checks):
    """An exact match does not authenticate the producing run or extra notes."""
    table = profile(source)
    grid, review = _render(table)
    if tsv != grid:
        raise ValueError("Table.tsv mismatch")
    if checks != review:
        raise ValueError("Checks.txt mismatch")
    return dict(table_match=True, rows=table["rows"], columns=len(table["columns"]),
                source_sha256=sha256(source).hexdigest(), table_sha256=sha256(tsv).hexdigest(),
                checks_sha256=sha256(checks).hexdigest())


def _plain(path, directory=False):
    info = path.lstat()
    if (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
            or not (stat.S_ISDIR if directory else stat.S_ISREG)(info.st_mode)):
        raise ValueError("expected plain input")


def _read(path, limit):
    _plain(path)
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError("oversized input")
    return data


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="original UTF-8 CSV with header")
    parser.add_argument("project", type=Path, help="folder containing Table.tsv and Checks.txt")
    args = parser.parse_args(argv)
    try:
        _plain(args.project, directory=True)
        # At most 12 columns, with a maximum of 28 bytes per total.
        result = check_table(_read(args.source, CSV_LIMIT),
                             _read(args.project / "Table.tsv", 1024),
                             _read(args.project / "Checks.txt", 512))
    except (OSError, ValueError, csv.Error):
        print(json.dumps(dict(table_match=False)), file=sys.stderr)
        return 1
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
