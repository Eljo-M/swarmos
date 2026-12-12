# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Regression checks for audit scope independent of signature and transport tests."""

from copy import deepcopy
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
            return dict(tool=tool, target="item_0", assertion=digest("file"),
                        arguments_hash=digest("args"), critical=False)
        grant = dict(apps=[], domains=[], tools=["copy", "readback", "snapshot", "move"],
                     roots=["selected_inputs", "workspace"], bytes=8, cost_micros=0,
                     critical=["external_send", "delete", "login", "payment"], expires_utc_ms=1)
        checkpoint = dict(tool="snapshot", target="workspace", arguments_hash=digest("expected"),
                          assertion=digest("expected"), critical=False)
        self.plan = dict(run="test", v=1, grant=grant, revision=0,
                         goal_hash=digest("workspace.organize.copies.v1"), nodes=[
            dict(id="import_0", agent="importer", needs=[], actions=[action("copy"), action("readback")]),
            dict(id="checkpoint", agent="reviewer", needs=["import_0"], actions=[checkpoint]),
            dict(id="organize_0", agent="organizer", needs=["checkpoint"],
                 actions=[action("move"), action("readback")])])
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

    def inspect(self, steps, change=None, policy=None):
        audit = Audit(json.dumps(self.plan).encode(), self.plan, "test", require)
        decision = dict(decision="approved", plan_hash=audit.plan_hash, grant=self.plan["grant"])
        actual = digest(json.dumps(decision, separators=(",", ":"), sort_keys=True))
        for i, (op, state, before, after) in enumerate(steps):
            row = dict(plan_hash=audit.plan_hash, tool_invocations=[op], status=state,
                       rollback_pointer="none" if i < 3 else "Snapshot", policy_proof=policy or actual,
                       pre_state_hash=digest(before), post_state_hash=digest(after))
            audit.observe(row | (change or {}).get(i, {}))
        return audit.result()

    def test_constant_but_unrelated_policy(self):
        with self.assertRaisesRegex(Rejected, "policy"):
            self.inspect(self.steps, policy=digest("unrelated"))

    def test_reject_rebound_plan(self):
        original = self.plan
        for path, value in [
            (("revision",), True), (("v",), 1.0), (("goal_hash",), digest("other")),
            (("grant", "domains"), ["example.org"]), (("grant", "apps"), ["browser"]),
            (("grant", "roots"), ["workspace", "other"]), (("grant", "critical"), []),
            (("grant", "cost_micros"), False), (("grant", "expires_utc_ms"), 0),
            (("grant", "bytes"), 1), (("grant", "bytes"), (16 << 20)+2),
            (("grant", "tools"), ["copy", "send"]), (("grant", "extra"), True),
            (("nodes", 0, "agent"), "reviewer"), (("nodes", 0, "needs"), ["checkpoint"]),
            (("nodes", 1, "needs"), []), (("nodes", 2, "id"), "import_0"),
            (("nodes", 2, "actions", 1, "arguments_hash"), digest("other")),
            (("nodes", 0, "actions", 0, "critical"), True),
            (("nodes", 1, "actions", 0, "assertion"), digest("other")),
        ]:
            self.plan = deepcopy(original)
            target = self.plan
            for key in path[:-1]:
                target = target[key]
            target[path[-1]] = value
            with self.subTest(path=path, value=value), self.assertRaises(Rejected):
                self.inspect(self.steps)

    def test_scoped_restore(self):
        self.assertEqual(self.inspect(self.steps),
                         dict(file_readbacks=1, restored_snapshot=digest("base"), blocked_observations=0))

    def test_offline_plan_cannot_gain_a_connection(self):
        # Recompute the plan and policy hashes for each change. A matching
        # digest alone cannot authorize a different execution profile.
        original = self.plan

        def rejected(path, *values):
            for value in values:
                self.plan = deepcopy(original)
                target = self.plan
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                with self.subTest(path=path, value=value), self.assertRaises(Rejected):
                    self.inspect(self.steps)

        nodes = original["nodes"]
        for i, node in enumerate(nodes):
            for j in range(len(node["actions"])):
                action = ("nodes", i, "actions", j)
                rejected(action + ("tool",), "mcp_call", "external_send", "cloud", "stdio")
                rejected(action + ("target",), "model_1", "server_a", "server_b")
                rejected(action + ("critical",), True, 0, 1, None)
                rejected(action + ("connection",), "server_a")
                rejected(action + ("schema_hash",), digest("schema"))
                rejected(action + ("grant_id",), "one")
            for dep in [n["id"] for n in nodes] + ["absent"]:
                rejected(("nodes", i, "needs"), node["needs"] + [dep])
            for other in nodes:
                if other != node:
                    rejected(("nodes", i, "agent"), other["agent"])
        rejected(("grant", "apps"), ["excel"], ["desktop"])
        rejected(("grant", "domains"), ["example.org"], ["localhost"])
        rejected(("grant", "critical"), [], ["mcp_call"], ["payment"])
        rejected(("grant", "tools"), original["grant"]["tools"] + ["mcp_call"])
        rejected(("grant", "cost_micros"), None, False, True, -1, 0.0, 1, "0", 2**53)
        for field in original["grant"]:
            self.plan = deepcopy(original)
            del self.plan["grant"][field]
            with self.subTest(missing=field), self.assertRaises(Rejected):
                self.inspect(self.steps)

    def test_offline_receipts_reject_external_invocations(self):
        for i, (operation, *_) in enumerate(self.steps):
            for tools in (["mcp_call"], [operation, "mcp_call"]):
                with self.subTest(index=i, tools=tools), self.assertRaises(Rejected):
                    self.inspect(self.steps, {i: {"tool_invocations": tools}})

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
