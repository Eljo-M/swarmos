# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from hashlib import sha256
import json
import unittest

if __package__:
    from .bundle import Rejected
    from .team_chat import assignment_roles, chat_outputs
else:
    from bundle import Rejected
    from team_chat import assignment_roles, chat_outputs


def digest(text):
    return sha256(text.encode()).hexdigest()


def rows(actions):
    """Model the already authenticated bodies consumed by the action checker."""
    state = digest("plan")
    result = []
    for tool, status, text in actions:
        result.append(dict(plan_hash=digest("plan"), policy_proof=digest("policy"),
                           pre_state_hash=state, post_state_hash=digest(text),
                           tool_invocations=[tool], status=status, rollback_pointer="none"))
        state = digest(text)
    return result


JOBS = [("Analyst", "Report the exact sum for column 2"),
        ("Auditor", "Check missing values in column 2"),
        ("Analyst", "Count numeric values in column 2"),
        ("Editor", "Check the final wording for column 2")]
PLAN = [("team.request", "prepared", "request"), ("team.plan", "observed", "plan text")]
FINAL = [("answer.request", "prepared", "question"), ("answer.complete", "observed", "draft")]
RETRY = [("answer.retry", "prepared", "reworded"), ("answer.retry.result", "observed", "retry")]
CSV = [("answer.csv", "verified", "checked")]
MATH = [("answer.arithmetic", "verified", "42")]


def team(n, checked=True):
    raw = json.dumps([dict(role=r, task=t, output="") for r, t in JOBS[:n]], separators=(",", ":"))
    actions = PLAN + [("team.assignments", "verified", raw)]
    for start in range(1, n + 1, 2):
        pair = [f"agent{i}" for i in range(start, min(n + 1, start + 2))]
        actions.extend((a + ".request", "prepared", a + "?") for a in pair)
        for a in reversed(pair):
            actions.append((a + ".answer", "observed", a + " draft"))
            if checked:
                actions.append((a + ".compute", "verified", a))
    return raw.encode(), actions


class TeamChatTests(unittest.TestCase):
    def test_checked_outputs_in_dispatch_order(self):
        for n in range(5):
            roster, actions = team(n)
            self.assertEqual(assignment_roles(roster), [r for r, _ in JOBS[:n]])
            actual = chat_outputs(rows(actions + FINAL + CSV), n, assignments=roster, analysis=True)
            self.assertEqual(actual, [digest("checked")] + [digest(f"agent{i}") for i in range(1, n+1)])

    def test_solo_and_empty_auto(self):
        for tail, value in [([], "draft"), (MATH, "42"), (CSV, "checked"), (RETRY, "retry")]:
            self.assertEqual(chat_outputs(rows(FINAL + tail), 0), [digest(value)])
        with self.assertRaises(Rejected):
            chat_outputs(rows(FINAL), 0, assignments=b"[]")
        with self.assertRaises(Rejected):
            chat_outputs(rows(team(1)[1][:3] + FINAL), 0)

    def test_checked_and_unchecked_arithmetic(self):
        for computed in [True, False]:
            _, actions = team(1, computed)
            self.assertEqual(chat_outputs(rows(actions + FINAL + MATH), 1, analysis=False),
                             [digest("42"), digest("agent1" if computed else "agent1 draft")])

    def test_planner_correction_can_repair_repeated_tasks_once(self):
        _, actions = team(2, False)
        corrected = [("team.request", "prepared", "corrected")] + actions[1:]
        self.assertEqual(chat_outputs(rows(PLAN + corrected + FINAL), 2),
                         [digest(t) for t in ("draft", "agent1 draft", "agent2 draft")])
        for bad in [PLAN + actions, PLAN + corrected[:2] + corrected, actions[1:],
                    actions[:2] + actions[3:], actions[:3] + actions[2:]]:
            with self.assertRaises(Rejected):
                chat_outputs(rows(bad + FINAL), 2)

    def test_reject_answer_reordering_and_missing_reader(self):
        for tail in [RETRY[:1], RETRY[1:], RETRY + RETRY, RETRY + CSV, CSV + RETRY, CSV + MATH,
                     [("answer.retry", "prepared", "question"), RETRY[1]],
                     [("answer.csv", "observed", "checked")], [("answer.csv", "verified", "")]]:
            with self.assertRaises(Rejected):
                chat_outputs(rows(FINAL + tail), 0)
        for tail in [RETRY, CSV]:
            with self.assertRaises(Rejected):
                chat_outputs(rows(FINAL + tail), 0, analysis=False)

    def test_reject_partial_or_displaced_computations(self):
        _, actions = team(3)
        for i in range(len(actions)):
            with self.subTest(missing=actions[i][0]), self.assertRaises(Rejected):
                chat_outputs(rows(actions[:i] + actions[i+1:] + FINAL + CSV), 3)
        for i, j in [(3, 4), (5, 7), (6, 8), (7, 10)]:
            changed = actions.copy()
            changed[i], changed[j] = changed[j], changed[i]
            with self.assertRaises(Rejected):
                chat_outputs(rows(changed + FINAL + CSV), 3)
        for tail in [[], RETRY]:
            with self.assertRaises(Rejected):
                chat_outputs(rows(actions + FINAL + tail), 3)
        with self.assertRaises(Rejected):
            chat_outputs(rows(team(2, False)[1] + FINAL + CSV), 2)

    def test_assignment_commitment_and_schema(self):
        raw, actions = team(2)
        for changed in [raw.replace(b"Analyst", b"Writer"), raw.replace(b"column 2", b"column 3")]:
            with self.assertRaises(Rejected):
                chat_outputs(rows(actions + FINAL + CSV), 2, assignments=changed)
        for invalid in [b"{", raw + b"\n", raw.replace(b"Analyst", b"Root"),
                        raw.replace(b'"output":""', b'"output":"draft"'),
                        raw.replace(b'"output":""', b'"output":"","output":""'),
                        raw.replace(JOBS[1][1].encode(), JOBS[0][1].upper().encode())]:
            with self.assertRaises(Rejected):
                assignment_roles(invalid)
