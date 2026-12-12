# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from contextlib import redirect_stderr, redirect_stdout
import csv
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from .table import check_table, main, project_files
else:
    from table import check_table, main, project_files


class TableTests(unittest.TestCase):
    # Same output vector as mixed_project_outputs in desktop/src/windows.rs.
    source = b'amount,label\r\n0.10,"text, with\nnewline"\r\n0.2,\r\n'
    header = b"column\tblank\tnumeric\tsum\n"
    tsv = header + b"2\t1\t0\t\n1\t0\t2\t0.30"
    checks = b"Column 1: complete\nColumn 2: 1 blank"

    def test_mixed_project_outputs(self):
        self.assertEqual(project_files(self.source), (self.tsv, self.checks))
        result = check_table(self.source, self.tsv, self.checks)
        self.assertEqual(result, dict(table_match=True, rows=2, columns=2,
                                      source_sha256=sha256(self.source).hexdigest(),
                                      table_sha256=sha256(self.tsv).hexdigest(),
                                      checks_sha256=sha256(self.checks).hexdigest()))

    def test_text_blank_mixed_and_signed_totals(self):
        source = (b'\xef\xbb\xbfempty,mixed,net,price\n,1,-1,+0.500\n'
                  b' ,=1+2,0.999999,-0.5\n\n')
        self.assertEqual(project_files(source), (
            self.header + b"4\t0\t2\t0.000\n3\t0\t2\t-0.000001\n2\t0\t1\t\n1\t2\t0\t",
            b"Column 1: 2 blank\nColumn 2: complete\nColumn 3: complete\nColumn 4: complete"))

    def test_numeric_order_and_limits(self):
        line = b",".join(str(i).encode() for i in range(1, 13))
        grid, checklist = project_files(line + b"\n" + line)
        self.assertEqual(grid, self.header + b"\n".join(
            f"{i}\t0\t1\t{i}".encode() for i in range(12, 0, -1)))
        self.assertEqual(checklist, b"\n".join(
            f"Column {i}: complete".encode() for i in range(1, 13)))
        source = b"n\n" + b"-99999999999999.999999\n" * 10000
        self.assertEqual(project_files(source), (
            self.header + b"1\t0\t10000\t-999999999999999999.990000", b"Column 1: complete"))

    def test_wrong_bytes(self):
        for slot, body in enumerate((self.tsv, self.checks)):
            for i in range(len(body)):
                files = [self.tsv, self.checks]
                files[slot] = body[:i] + bytes([body[i] ^ 1]) + body[i + 1:]
                with self.subTest(index=i, slot=slot), self.assertRaises(ValueError):
                    check_table(self.source, *files)
        for grid, checks in [
            (self.header + b"1\t0\t2\t0.30\n2\t1\t0\t", self.checks),
            (self.tsv, b"Column 2: 1 blank\nColumn 1: complete"),
            (self.tsv.replace(b"0.30", b"0.3"), self.checks),
            (self.tsv.replace(b"\t\n", b"\n"), self.checks),
            (self.tsv.replace(b"\n", b"\r\n"), self.checks),
            (self.tsv + b"\n", self.checks), (self.tsv, self.checks + b"\n"),
            (b"\xef\xbb\xbf" + self.tsv, self.checks), (self.tsv, b"\xef\xbb\xbf" + self.checks),
        ]:
            with self.subTest(grid=grid, checks=checks), self.assertRaises(ValueError):
                check_table(self.source, grid, checks)
        with self.assertRaises(ValueError):
            check_table(self.source.replace(b"0.10", b"0.11"), self.tsv, self.checks)

    def test_invalid_sources(self):
        for source in [b"", b"a\n", b"a,b\n3", b'a\n"unterminated', b"h\n\x00",
                       b"h\n\xff", b"h\n" + b"1\n" * 10001, b"," * 12 + b"\na"]:
            with self.subTest(size=len(source)), self.assertRaises((ValueError, csv.Error)):
                project_files(source)

    def test_cli_is_read_only(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp)
            source = folder / "input.csv"
            source.write_bytes(self.source)
            (folder / "Table.tsv").write_bytes(self.tsv)
            checks = folder / "Checks.txt"
            checks.write_bytes(self.checks)
            (folder / "Agent-3.txt").write_bytes(b"unrelated")

            def invoke(ok):
                output, errors = StringIO(), StringIO()
                before = {p.name: p.read_bytes() for p in folder.iterdir()}
                with redirect_stdout(output), redirect_stderr(errors):
                    code = main([str(source), str(folder)])
                self.assertEqual(code, 0 if ok else 1)
                self.assertEqual((errors if ok else output).getvalue(), "")
                self.assertEqual(json.loads((output if ok else errors).getvalue())["table_match"], ok)
                self.assertEqual(before, {p.name: p.read_bytes() for p in folder.iterdir()})

            invoke(True)
            checks.write_bytes(b"private" * 100)
            invoke(False)
            checks.unlink()
            invoke(False)
            checks.write_bytes(self.checks)
            source.write_bytes(b"z" * 262145)
            invoke(False)


if __name__ == "__main__":
    unittest.main()
