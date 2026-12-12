# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Semantic checks on correctly signed Windows team traces."""

from io import BytesIO
from itertools import zip_longest
import json
import unittest

if __package__:
    from . import bundle, test_bundle
    from .team_desktop import desktop
else:
    import bundle
    import test_bundle
    from team_desktop import desktop


class DesktopOrder(unittest.TestCase):
    def setUp(self):
        self.signer = test_bundle.Teams()
        self.signer.setUp()
        self.addCleanup(self.signer.doCleanups)
        self.roles = ["Analyst", "Auditor", "Editor", "Analyst"]

    def signed(self, *lanes, roles=None, change=None):
        roster = self.roles if roles is None else roles
        start = test_bundle.digest("desktop plan")
        events = [("host.start", "prepared", start)]
        for actions in zip_longest(*lanes):
            for slot, action in enumerate(actions):
                if action is None:
                    continue
                role = roster[slot] if roster else "Assistant"
                tool = f"windows.{slot}.{role}.{action}"
                events.append((tool, "verified" if action == "save" else "observed",
                               test_bundle.digest(f"{len(events)}:{tool}")))
        if change:
            index, field, value = change
            event = list(events[index])
            event[field] = value
            events[index] = tuple(event)
        self.signer.sign("desktop", events, start)
        raw = (self.signer.root / "desktop" / "receipts.jsonl").read_bytes()
        bundle.verify(BytesIO(raw), **json.loads(self.signer.anchors["desktop"]))
        return [json.loads(bytes.fromhex(json.loads(line)["body"])) for line in raw.splitlines()]

    def test_interleaved_project_and_notes(self):
        for count in (1, 12):
            for size in (2, 3, 4):
                lanes = [["open"] + ["row"] * count + ["sort", "save"],
                         ["open"] + ["check"] * count + ["save"],
                         ["open", "insert", "save"], ["open"] + ["insert"] * 28 + ["save"]]
                rows = self.signed(*lanes[:size])
                self.assertEqual(desktop(rows, self.roles[:size]), count)
                with self.assertRaises(bundle.Rejected):
                    bundle.desktop(rows, self.roles[:size])

    def test_notes_and_assistant(self):
        for size in range(5):
            roles = self.roles[:size]
            lanes = [["open", "insert", "save"]] * max(1, size)
            self.assertEqual(desktop(self.signed(*lanes, roles=roles), roles), 0)
        for count in (0, 28, 29):
            rows = self.signed(["open"] + ["insert"] * count + ["save"])
            if count == 28:
                self.assertEqual(desktop(rows, self.roles[:1]), 0)
            else:
                with self.assertRaises(bundle.Rejected):
                    desktop(rows, self.roles[:1])

    def test_malformed_project(self):
        grid = "open row sort save"
        checks = "open check save"
        note = "open insert save"
        for lanes in [(grid,), (grid, note), (note, checks), (checks, grid),
                      ("open sort save", checks), ("open sort row save", checks),
                      ("open row save", checks), ("open row sort sort save", checks),
                      ("open row sort save row", checks), (grid, "open check check save"),
                      ("open row row sort save", checks), (grid, "open check"),
                      ("open " + "row " * 13 + "sort save", "open " + "check " * 13 + "save"),
                      (grid, checks, checks), (grid, checks, "open insert insert"),
                      (note, "open open insert save"), ("open num1Button equalButton",)]:
            with self.subTest(lanes=lanes):
                rows = self.signed(*(s.split() for s in lanes))
                with self.assertRaises(bundle.Rejected):
                    desktop(rows, self.roles[:len(lanes)])

    def test_signed_wrong_slot_status_or_origin(self):
        for change in [(0, 0, "host.stop"), (0, 1, "observed"), (0, 2, test_bundle.digest("other")),
                       (1, 0, "windows.00.Analyst.open"), (1, 0, "windows.0.Auditor.open"),
                       (1, 0, "windows.4.Analyst.open"), (2, 0, "windows.0.Calculator.insert"),
                       (2, 1, "verified"), (3, 1, "observed")]:
            with self.subTest(change=change):
                rows = self.signed(["open", "insert", "save"], change=change)
                with self.assertRaises(bundle.Rejected):
                    desktop(rows, self.roles[:1])
        rows = self.signed(["open", "insert", "save"])
        with self.assertRaises(bundle.Rejected):
            desktop(rows, self.roles)


if __name__ == "__main__":
    unittest.main()
