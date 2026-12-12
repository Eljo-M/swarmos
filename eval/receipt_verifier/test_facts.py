# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

import csv
from hashlib import sha256
import unittest

if __package__:
    from .facts import check_facts, profile
else:
    from facts import check_facts, profile


class FactTests(unittest.TestCase):
    source = (b'\xef\xbb\xbflabel,amount,id\r\n"two,\nlines",+0.10,7\r\n'
              b'=IGNORE(),0.2,text\r\n\r\nend, ,2')
    claim = ("CSV with header · 3 data rows\n"
             "Column 1 · 0 blank, 0 numeric\n"
             "Column 2 · 1 blank, 2 numeric, sum 0.30\n"
             "Column 3 · 0 blank, 2 numeric\n").encode()

    def test_readback(self):
        result = check_facts(self.source, self.claim)
        self.assertEqual(result, dict(facts_match=True, rows=3, columns=3,
                                      summary_sha256=sha256(self.claim).hexdigest(),
                                      source_sha256=sha256(self.source).hexdigest()))

    def test_wrong_claim(self):
        for old, new in [(b"3 data", b"2 data"), (b"0.30", b"0.3"), (b"0.30", b"0.31"),
                         (b"1 blank", b"0 blank"), (b"2 numeric", b"1 numeric"),
                         (b"\n", b"\r\n"), (b"numeric\n", b"numeric, sum 9\n")]:
            with self.subTest(change=new), self.assertRaises(ValueError):
                check_facts(self.source, self.claim.replace(old, new))
        with self.assertRaises(ValueError):
            check_facts(self.source.replace(b"0.2", b"0.200001"), self.claim)

    def test_exact_scale(self):
        for data, expected in [(b"-0.00\n+0", "0.00"), (b"-1\n 0.999999 ", "-0.000001"),
                               (b"99999999999999.000001\n-99999999999999", "0.000001"),
                               (b"-00003\n+0002", "-1"), (b'""\n ', None)]:
            with self.subTest(data=data):
                self.assertEqual(profile(b"n\n" + data)["columns"][0]["total"], expected)

    def test_numeric_grammar(self):
        for cell in ["+", "1.", ".2", "1e3", "NaN", "inf", "1_2", "１２", "1.0000001",
                     "100000000000000", "1.0.0", "--1", "=1+2", "1%"]:
            with self.subTest(cell=cell):
                self.assertEqual(profile(f"n\n1\n{cell}".encode())["columns"][0],
                                 dict(blank=0, numeric=1, total=None))

    def test_bounds(self):
        maximum = b"n\n" + b"99999999999999.999999\n" * 10000
        self.assertEqual(profile(maximum)["columns"][0]["total"], "999999999999999999.990000")
        for source in [b"", b"n\n\n", b"n\n\xff", b"n\n\0", b"n\n1,2", b'n\n"bad',
                       maximum + b"1", b"," * 12 + b"\n" + b"," * 12, b"x" * 262145]:
            with self.subTest(size=len(source)), self.assertRaises((ValueError, csv.Error)):
                profile(source)

    def test_profile_json(self):
        raw = b'{"columns":[{"total":"3","blank":0,"numeric":1}],"rows":1}'
        self.assertTrue(check_facts(b"x\n3", raw, profile_json=True)["facts_match"])
        for wrong in [b'"rows":true', b'"rows":1.0', b'"rows":9,"rows":1', b'"rows":1,"id":0',
                      b'"rows":2']:
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                check_facts(b"x\n3", raw.replace(b'"rows":1', wrong), profile_json=True)
        with self.assertRaises(ValueError):
            check_facts(b"x\n3", raw.replace(b'"3"', b'3'), profile_json=True)
