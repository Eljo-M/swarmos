# SPDX-License-Identifier: MIT
"""Smoke, negative and plan-allocation checks. Run with unittest discover."""
from copy import deepcopy
import json
from pathlib import Path
from shutil import copytree
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from . import check_reads as reads
else:
    import check_reads as reads

ROOT = Path(__file__).resolve().parent/"reads25"
P = "ES256-TPM-PCP"
PIN = "846d9f46b0e2df3eb181d1c972c5ffeb35a5a67d8337f228bcd7bd36360f43d0"


def verify(folder=ROOT, **opts):
    return reads.verify(folder/"evidence", folder/"pin.json", **opts)


class PublicReads(unittest.TestCase):
    def setUp(self):
        raw = (ROOT/"pin.json").read_bytes()
        self.assertEqual(reads.digest(raw), PIN)
        self.pin = json.loads(raw)

    def test_verified_and_redacted(self):
        result = verify(algorithm=P, commitments_only=True)
        self.assertIs(result["verified"], True)
        self.assertEqual((result["records"], result["jobs"], result["workers"]), (34, 2, 9))
        for field in ("hardware_attested", "research_content_verified", "overlap_verified",
                      "gallery_files_checked", "remote_source_verified"):
            self.assertIs(result[field], False)
        with self.assertRaises(reads.Rejected):
            verify(algorithm=P)
        with self.assertRaises(reads.Rejected):
            verify(commitments_only=True)

    def test_corrupt_chain_at_each_level(self):
        for log in (ROOT/"evidence").glob("*/receipts.jsonl"):
            with self.subTest(folder=log.parent.name), TemporaryDirectory() as d:
                folder = copytree(ROOT, Path(d)/"copy")
                changed = folder/log.relative_to(ROOT)
                rows = changed.read_bytes().splitlines()
                row = json.loads(rows[-1])
                sig = row["signature"]
                row["signature"] = ("0" if sig[0] != "0" else "1")+sig[1:]
                rows[-1] = reads.encode(row)
                changed.write_bytes(b"\n".join(rows)+b"\n")
                with self.assertRaises(reads.Rejected):
                    verify(folder, algorithm=P, commitments_only=True)

    def test_substitutions(self):
        for mutation in ("worker", "reorder", "outcome", "swap", "profile", "reused", "extra"):
            with self.subTest(mutation=mutation), TemporaryDirectory() as d:
                folder = copytree(ROOT, Path(d)/"records")
                root = folder/"evidence"
                parent = next(root.glob("reads-*"))
                p = deepcopy(self.pin)
                if mutation in ("worker", "reorder"):
                    plan = json.loads((parent/"plan.json").read_bytes())
                    if mutation == "worker":
                        plan["jobs"][0]["workers"] -= 1
                    else:
                        plan["jobs"].reverse()
                    (parent/"plan.json").write_bytes(reads.encode(plan))
                    p["plan_hash"] = reads.digest(reads.encode(plan))
                if mutation == "outcome":
                    (parent/"results.json").write_bytes(b"[]")
                if mutation == "swap":
                    p["children"].reverse()
                if mutation == "profile":
                    p["children"][1]["public_key"] = "f"*64
                if mutation == "reused":
                    p["children"][0]["nonce"] = p["anchor"]["nonce"]
                if mutation == "extra":
                    (next(root.glob("research-*"))/"misleading.txt").write_bytes(b"")
                (folder/"pin.json").write_bytes(reads.encode(p))
                with self.assertRaises(reads.Rejected):
                    verify(folder, algorithm=P, commitments_only=True)

    def test_worker_allocation(self):
        original = json.loads(next((ROOT/"evidence").glob("reads-*/plan.json")).read_bytes())
        for cap, workers, expected in [(0,9,[7,2]), (12,9,[7,2]), (1,1,[1,1]),
                                       (2,2,[1,1]), (3,3,[2,1]), (4,4,[2,2])]:
            p = deepcopy(original)
            p.update(requested=cap, workers=workers)
            for j,w in zip(p["jobs"],expected):
                j["workers"] = w
            reads.validate(p)
            p["jobs"][0]["workers"] += 1
            with self.assertRaises(reads.Rejected):
                reads.validate(p)
        for bad in (True, 1.0, 12, None, -1):
            p = deepcopy(original)
            p["jobs"][1]["workers"] = bad
            with self.assertRaises(reads.Rejected):
                reads.validate(p)
