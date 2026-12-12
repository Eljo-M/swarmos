# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Regression checks for audit scope independent of signature and transport tests."""

from hashlib import sha256
import json
import unittest

if __package__:
    from .audit import Audit
    from .verify import require, Rejected
else:
    from audit import Audit
    from verify import require, Rejected


def digest(s):
    return sha256(s.encode()).hexdigest()


class AuditTest(unittest.TestCase):
    def setUp(self):
        def action(tool):
            return dict(tool=tool, target="item_0", assertion=digest("file"))
        self.plan = dict(run="test", v=1, nodes=[
            dict(actions=[action("copy"), action("readback")]),
            dict(actions=[dict(tool="snapshot", target="workspace")]),
            dict(actions=[action("move"), action("readback")])])
        self.steps = [
            ("workspace.open", "observed", "empty", "empty"),
            ("import.0", "prepared", "empty", "empty"),
            ("import.0", "applied", "empty", "base"),
            ("snapshot", "prepared", "base", "base"),
            ("snapshot.copy.0", "verified", "file", "file"),
            ("snapshot", "verified", "base", "base"),
            ("organize.0", "prepared", "base", "base"),
            ("organize.0", "applied", "base", "edited"),
            ("workspace.verify", "verified", "edited", "edited"),
            ("restore.0", "prepared", "edited", "edited"),
            ("restore.0", "applied", "edited", "base"),
            ("rollback.verify", "restored", "base", "base")]

    def inspect(self, steps, change=None):
        audit = Audit(json.dumps(self.plan).encode(), self.plan, "test", require)
        for i, (op, state, before, after) in enumerate(steps):
            row = dict(plan_hash=audit.plan_hash, tool_invocations=[op], status=state,
                       rollback_pointer="none" if i < 3 else "Snapshot", policy_proof=digest("p"),
                       pre_state_hash=digest(before), post_state_hash=digest(after))
            audit.observe(row | (change or {}).get(i, {}))
        return audit.result()

    def test_scoped_restore(self):
        self.assertEqual(self.inspect(self.steps),
                         dict(file_readbacks=1, restored_snapshot=digest("base"), blocked_observations=0))

    blocked = ("rollback.check", "blocked", "external", "external")
    snapshot = ("rollback.snapshot.check", "blocked", "changed", "changed")
    checks = [("rollback.snapshot.recheck", "verified", "base", "base"),
              ("rollback.recheck", "verified", "edited", "edited")]

    def retry(self, records):
        return self.steps[:9] + records + self.steps[9:]

    def test_read_only_conflict_and_recovery(self):
        for records in [[self.blocked], [self.snapshot], [self.snapshot, self.blocked, self.blocked]]:
            self.assertEqual(self.inspect(self.retry(records+self.checks))["blocked_observations"],
                             len(records))

    def test_reject_broken_recovery(self):
        a, b = self.checks
        for records in [[a, b], [self.blocked], [self.blocked, b], [self.snapshot, a],
                        [self.blocked, b, a], [self.blocked, a, self.snapshot, b],
                        [self.blocked, a, b, self.blocked, a, b]]:
            with self.subTest(records=records), self.assertRaises(Rejected):
                self.inspect(self.retry(records))
        for i in range(len(self.steps)+1):
            if i != 9:
                with self.subTest(position=i), self.assertRaises(Rejected):
                    self.inspect(self.steps[:i]+[self.blocked, a, b]+self.steps[i:])

    def test_scope_is_exact(self):
        for event, expected in [(self.blocked, "edited"), (self.snapshot, "base")]:
            steps = self.retry([event]+self.checks)
            for i in (9, 10, 11):
                for delta in [dict(pre_state_hash=digest("unseen")), dict(status="applied"),
                              dict(policy_proof=digest("changed")), dict(rollback_pointer="none"),
                              dict(pre_state_hash=digest(expected if i == 9 else "other"),
                                   post_state_hash=digest(expected if i == 9 else "other"))]:
                    with self.subTest(i=i, delta=delta), self.assertRaises(Rejected):
                        self.inspect(steps, {i: delta})

    def test_sparse_selection_rejected(self):
        for node in (0, 2):
            for action in self.plan["nodes"][node]["actions"]:
                action["target"] = "item_1"
        with self.assertRaises(Rejected):
            self.inspect(self.steps)

    def test_missing_operation(self):
        for i in range(len(self.steps)):
            with self.subTest(index=i), self.assertRaises(Rejected):
                self.inspect(self.steps[:i]+self.steps[i+1:])

    def test_readback_is_bound(self):
        for event in [("snapshot.copy.0", "verified", "base", "base"),
                      ("snapshot.copy.1", "verified", "file", "file"),
                      ("snapshot.copy.0", "applied", "file", "file"),
                      ("snapshot.copy.0", "verified", "other", "file")]:
            with self.subTest(event=event), self.assertRaises(Rejected):
                self.inspect(self.steps[:4]+[event]+self.steps[5:])

    def test_different_snapshot(self):
        with self.assertRaises(Rejected):
            self.inspect(self.steps[:-2]+[("restore.0", "applied", "edited", "empty"),
                                          ("rollback.verify", "restored", "empty", "empty")])

    def test_conflicting_assertions(self):
        self.plan["nodes"][2]["actions"][1]["assertion"] = digest("different")
        with self.assertRaises(Rejected):
            self.inspect(self.steps)


if __name__ == "__main__":
    unittest.main()
