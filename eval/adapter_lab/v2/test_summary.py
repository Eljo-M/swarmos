# SPDX-License-Identifier: MIT
"""Mutation tests against public aggregate data only."""
from pathlib import Path
import copy
import json
import runpy
import unittest

root = Path(__file__).resolve().parent
check = runpy.run_path(str(root / "check.py"))


class Checks(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.test = json.loads((root / "test-summary.json").read_bytes())

    def corrupt(self, path, value):
        changed = copy.deepcopy(self.test)
        target = changed
        for field in path.split(".")[:-1]:
            target = target[field]
        target[path.split(".")[-1]] = value
        with self.assertRaises(ValueError, msg=path):
            check["verify_summary"](changed, "test")

    def test_public_evidence(self):
        snapshot = check["verify"]()
        self.assertTrue(snapshot["policy_validation_replayed"])
        self.assertFalse(snapshot["test_rows_verified"])
        self.assertEqual(snapshot["checked"]["test"]["adapter_gated"], {"critical_misses": 1, "exact": 129})

    def test_outcome_and_scope(self):
        for key, value in [("promotion", True), ("decision", "promoted"), ("hardware_attested", True),
                           ("status", "pending"), ("tool_access", 0), ("released", True),
                           ("inactive", False), ("peak", 9 * 2**30), ("rejection_reasons", [])]:
            self.corrupt(key, value)

    def test_mixed_split_or_pin(self):
        self.corrupt("split", "validation")
        self.corrupt("pin", "0" * 64)
        with self.assertRaises(ValueError):
            check["get"](root / "validation-summary.json", check["RESULTS"]["test"])

    def test_group_sums(self):
        for key in ("by_language.sq.policy.matches", "by_stratum.page.adapter.matches",
                    "totals.adapter.matches", "totals.policy.critical_misses"):
            self.corrupt(key, 0)

    def test_counts_and_ranges(self):
        self.corrupt("totals.adapter.n", False)
        self.corrupt("totals.adapter_free_gated.critical_misses", -1)
        self.corrupt("totals.base_free_gated.explain", 21)

    def test_pair_arithmetic(self):
        self.corrupt("paired.adapter_vs_base.gained", 0)
        self.corrupt("paired.adapter_vs_base.lost", -1)
        self.corrupt("paired.adapter_gated_vs_policy.delta_pp", 12.5)
        self.corrupt("paired.adapter_gated_vs_policy.descriptive_95_cluster_interval_pp", [1, -1])


if __name__ == "__main__":
    unittest.main()
