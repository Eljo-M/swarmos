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

    def inspect(self, steps):
        audit = Audit(json.dumps(self.plan).encode(), self.plan, "test", require)
        for op, state, before, after in steps:
            audit.observe(dict(plan_hash=audit.plan_hash, tool_invocations=[op], status=state,
                               pre_state_hash=digest(before), post_state_hash=digest(after)))
        return audit.result()

    def test_scoped_restore(self):
        self.assertEqual(self.inspect(self.steps),
                         dict(file_readbacks=1, restored_snapshot=digest("base")))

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
