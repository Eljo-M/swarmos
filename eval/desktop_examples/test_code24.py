# SPDX-License-Identifier: MIT
"""Independent reconstruction of the two comparison journeys on a known fixture."""
from pathlib import Path
import unittest

if __package__:
    from . import check_research as core
else:
    import check_research as core

ROOT = Path(__file__).resolve().parent / "code24"
PROFILE = "ES256-TPM-PCP"
POLICIES = {
    False: "06029df004917055acbd6d22bcaeb261334155dcb5dc20f6918e332f5a5cde12",
    True: "92ccfda657e040a813fd3a7b1ba7c6775e59b343af93afff1487c2990f309f74",
}
h, parse = core.digest, core.parse
START = h(b"code-diff.initial")
ORIGINAL = b"const city = 'Oslo';\n"
PROPOSED = ORIGINAL.replace(b"Oslo", b"Osaka")


class ComparisonJourney(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.schemas = core.work.validators()
        pin = core.load(ROOT/"pin.json", 8192)
        if h(pin) != "94747c75d2f42ff0edc8c2a69144b4be201291dd4aeb35076e1d5967e6e74861":
            raise AssertionError("unexpected fixture pin")
        cls.pin = parse(pin)

    def entries(self, tag, policy, count):
        folder = ROOT/"evidence"/tag
        a = self.pin[tag]["anchor"]
        raw = core.load(folder/"anchor.json", 4096)
        self.assertEqual(raw, core.encode(a))
        core.anchor(a, count, self.schemas, algorithm=PROFILE)
        with self.assertRaises(core.work.Rejected):
            core.anchor(a, count, self.schemas, algorithm="Ed25519-SW")
        manifest = core.load(folder/"plan.json", 4096)
        self.assertEqual(h(manifest), self.pin[tag]["plan_hash"])
        plan = parse(manifest)
        self.assertEqual(plan["run"], a["run"])
        receipts = core.load(folder/"receipts.jsonl", 64000)
        rows = core.ledger(receipts, a, h(manifest), policy, self.schemas, algorithm=PROFILE)
        return folder, plan, rows, h(raw)

    def test_approved_snapshots(self):
        self.assertEqual(set(self.pin), {"copies", "copies-read", "editor", "editor-read"})
        for field, count in [("nonce", 4), ("run", 4), ("public_key", 1)]:
            self.assertEqual(len({x["anchor"][field] for x in self.pin.values()}), count)
        for tag, launch in [("copies", False), ("editor", True)]:
            with self.subTest(tag=tag):
                first, plan, steps, link = self.entries(tag, POLICIES[launch], 3+int(launch))
                self.assertEqual(plan["schema"], "windows.code-diff.v1")
                self.assertIs(plan["open"], launch)
                self.assertEqual(plan["files"], ["Before.txt", "Proposed.txt"])
                self.assertEqual(plan["before"], h(ORIGINAL))
                self.assertEqual(plan["proposed"], h(PROPOSED))
                self.assertEqual(plan["policy"], POLICIES[launch])
                proposal = self.pin[tag]["plan_hash"]
                expected = [("code.review", "prepared", START, proposal),
                            ("code.before", "verified", proposal, h(ORIGINAL)),
                            ("code.proposed", "verified", h(ORIGINAL), h(PROPOSED))]
                if launch:
                    core.binary(plan["editor"], 32)
                    expected.append(("code.launch", "observed", h(PROPOSED), plan["editor"]))
                else:
                    self.assertIsNone(plan["editor"])
                self.assertEqual(steps, expected)
                final = PROPOSED if launch else PROPOSED.replace(b"Osaka", b"Osaka, Japan")
                self.assertEqual(core.load(first/"Before.txt", 1024), ORIGINAL)
                self.assertEqual(core.load(first/"Proposed.txt", 1024), final)
                policy = h(b"windows.code-review.v1.disk-only")
                saved, review, records, _ = self.entries(tag+"-read", policy, 2)
                self.assertEqual(review, dict(
                    schema="windows.code-review.v1", file="Reviewed.txt", handoff=link,
                    approved=proposal, changed=not launch, digest=h(final),
                    run=self.pin[tag+"-read"]["anchor"]["run"]))
                self.assertEqual(core.load(saved/"Reviewed.txt", 1024), final)
                self.assertEqual(records, [
                    ("code.read-saved", "observed", START, h(final)),
                    ("code.snapshot", "verified", h(final), h(final))])
