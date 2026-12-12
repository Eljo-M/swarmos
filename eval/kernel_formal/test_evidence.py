# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Failure-path tests. Optional integration cases mutate real native evidence."""

import copy
import json
import os
from pathlib import Path
import tempfile
import unittest
import xml.etree.ElementTree as ET

from evidence import (
    InvalidEvidence, ctest_summary, read_object, source_fingerprint,
    validate_benchmarks, validate_fault, validate_oracles,
)
from run import ROOT, atomic_json, command, unit_tests, validate_report


class EncodingTests(unittest.TestCase):
    def test_duplicate_keys(self):
        for text in (r'{"a":null,"\u0061":1}', '{"x":[{"k":1,"k":2}]}'):
            with self.subTest(text=text), self.assertRaises(InvalidEvidence):
                read_object(text)

    def test_nonfinite_or_nonobject(self):
        for text in ("null", "[]", '{"a":1e400}', '{"b":NaN}', '{"c":-Infinity}'):
            with self.subTest(text=text), self.assertRaises(InvalidEvidence):
                read_object(text)

    def test_trailing_document(self):
        with self.assertRaises(json.JSONDecodeError):
            read_object("{}{}")

    def test_atomic_publish_rejects_bad_encoding(self):
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder) / "evidence.json"
            first = source_fingerprint(ROOT)
            atomic_json(out, first)
            original = out.read_bytes()
            self.assertEqual(read_object(original), first)
            with self.assertRaises(ValueError):
                atomic_json(out, {"invalid": float("inf")})
            self.assertEqual(original, out.read_bytes())
            self.assertEqual([out], list(out.parent.iterdir()))

    def test_line_endings_and_generated_files(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "engine/core/ipc.hpp"
            path.parent.mkdir(parents=True)
            original = (ROOT / "engine/core/ipc.hpp").read_bytes().replace(b"\r\n", b"\n")
            path.write_bytes(original)
            first = source_fingerprint(root)
            path.write_bytes(original.replace(b"\n", b"\r\n"))
            self.assertEqual(source_fingerprint(root), first)
            generated = root / "engine/build/release/compile_commands.json"
            generated.parent.mkdir(parents=True)
            generated.write_bytes(b"[]")
            self.assertEqual(source_fingerprint(root), first)
            path.write_bytes(original + b"\n")
            self.assertNotEqual(source_fingerprint(root), first)
            path.rename(path.with_name("renamed.hpp"))
            self.assertNotEqual(source_fingerprint(root), first)

    def test_incomplete_or_wrong_suite(self):
        for bad in ({"suite": "dst_ifc"}, {"suite": "dst_storage", "seed": True},
                    {"suite": "dst_storage", "seed": 0, "seeds": 1, "passed": False}):
            with self.subTest(data=bad), self.assertRaises(InvalidEvidence):
                validate_fault(bad, "storage", 0, 1)
        with self.assertRaises(InvalidEvidence):
            validate_oracles({"status": "FAIL"})


@unittest.skipUnless(os.environ.get("KERNEL_BENCH_EXECUTABLE"), "requires an optimized benchmark")
class BenchmarkTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        executable = Path(os.environ["KERNEL_BENCH_EXECUTABLE"]).resolve(strict=True)
        cls.data = read_object(command([executable, "--seed", "17", "--repetitions", "2"]))
        validate_benchmarks(cls.data, 17, 2)

    def test_trial_corruption(self):
        data = copy.deepcopy(self.data)
        data["policy_vm"]["trial_ns_per_op"]["samples"][0] *= 2
        with self.assertRaises(InvalidEvidence):
            validate_benchmarks(data, 17, 2)

    def test_invalid_cache_baseline(self):
        data = copy.deepcopy(self.data)
        data["speculative_cache"]["speedup"] *= 2
        with self.assertRaises(InvalidEvidence):
            validate_benchmarks(data, 17, 2)

    def test_recall_counter_mismatch(self):
        data = copy.deepcopy(self.data)
        data["hybrid_index"]["relevant_hits"] += 1
        with self.assertRaises(InvalidEvidence):
            validate_benchmarks(data, 17, 2)

    def test_wrong_seed(self):
        with self.assertRaises(InvalidEvidence):
            validate_benchmarks(self.data, 18, 2)

    def test_worker_count_mismatch(self):
        data = copy.deepcopy(self.data)
        data["ipc"]["mpsc"]["messages_measured"] -= 1
        with self.assertRaises(InvalidEvidence):
            validate_benchmarks(data, 17, 2)


@unittest.skipUnless(os.environ.get("KERNEL_JUNIT"), "requires a unit-only CTest XML report")
class CTestTests(unittest.TestCase):
    def test_deleted_or_skipped_case(self):
        path = Path(os.environ["KERNEL_JUNIT"])
        tests = unit_tests(ROOT)
        ctest_summary(path, tests)
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "changed.xml"
            tree = ET.parse(path)
            first = tree.getroot().find("testcase")
            first.set("status", "notrun")
            tree.write(output)
            with self.assertRaises(InvalidEvidence):
                ctest_summary(output, tests)
            tree.getroot().remove(first)
            tree.write(output)
            with self.assertRaises(InvalidEvidence):
                ctest_summary(output, tests)


@unittest.skipUnless(os.environ.get("KERNEL_REPORT"), "requires an exported evidence file")
class ExportTests(unittest.TestCase):
    def test_live_report(self):
        data = read_object(Path(os.environ["KERNEL_REPORT"]).read_bytes())
        validate_report(data)
        bad = copy.deepcopy(data)
        bad["source"]["sha256"] = ""
        with self.assertRaises(InvalidEvidence):
            validate_report(bad)
        bad = copy.deepcopy(data)
        bad["verification"]["fault_matrix"]["ifc"]["passed"] -= 1
        with self.assertRaises(InvalidEvidence):
            validate_report(bad)
        for suite, counter in (("ifc", "blocked"), ("ifc", "accepted"),
                               ("storage", "rejected_restores"), ("storage", "torn_writes"),
                               ("merge_mus", "minimal_cores"), ("merge_mus", "permutations")):
            bad = copy.deepcopy(data)
            bad["verification"]["fault_matrix"][suite][counter] -= 1
            with self.subTest(suite=suite, counter=counter), self.assertRaises(InvalidEvidence):
                validate_report(bad)


if __name__ == "__main__":
    unittest.main()
