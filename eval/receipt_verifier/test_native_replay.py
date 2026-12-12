# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Native project replay checks against the recorded mixed17 exchange."""

from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
from shutil import copytree
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from . import bundle, native_replay, team_chat
else:
    import bundle
    import native_replay
    import team_chat


FIXTURE = Path(__file__).resolve().parents[1] / "desktop_examples/mixed17"
PIN = "c491f5a78deaa4e34c5707dcc1f93bf5c6c25e1a76b2f5e0d94ed79cc082b871"
ROLES = ["Analyst", "Auditor", "Analyst"]


class NativeReplay(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        root = FIXTURE / "chains"
        cls.result = bundle.inspect(root, PIN, ROLES, FIXTURE / "source.csv.txt",
                                    version="team-v2", project=FIXTURE / "outputs")
        cls.heads, cls.chains = {}, {}
        for directory in root.iterdir():
            cls.heads[directory.name] = json.loads((directory / "anchor.json").read_bytes())["final_hash"]
            lines = (directory / "receipts.jsonl").read_bytes().splitlines()
            cls.chains[directory.name] = [json.loads(bytes.fromhex(json.loads(s)["body"])) for s in lines]
        cls.outputs = team_chat.chat_outputs(cls.chains["chat"], len(ROLES), analysis=True)
        cls.original = json.loads((FIXTURE / "desktop.json").read_bytes())

    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.file = Path(tmp.name) / "desktop.json"
        self.project = copytree(FIXTURE / "outputs", Path(tmp.name) / "outputs")

    def check(self, log, chains=None, heads=None):
        self.file.write_bytes(json.dumps(log).encode())
        return native_replay.verify_replay(self.file, self.project, ROLES, chains or self.chains,
                                           heads or self.heads, self.outputs, self.result["project_columns"])

    def test_captured_project_and_turn_binding(self):
        self.assertEqual(self.check(self.original), 18)
        with self.assertRaisesRegex(bundle.Rejected, "host plan"):
            self.check(self.original, heads=self.heads | {"chat": self.heads["windows"]})
        with self.assertRaises(bundle.Rejected):
            native_replay.verify_replay(self.file, None, ROLES, self.chains, self.heads, self.outputs, 4)

    def test_editor_report_matches_numbered_export(self):
        for seat, other in [(1, 2), (2, 3), (3, 1)]:
            raw = (self.project / f"{seat:02d}-{ROLES[seat-1]}.txt").read_bytes()
            for digest in (self.chains[f"agent{other}"][-1]["post_state_hash"], sha256(raw).hexdigest()):
                changed = deepcopy(self.chains)
                changed[f"agent{seat}"][-1]["post_state_hash"] = digest
                with self.subTest(seat=seat, digest=digest), self.assertRaisesRegex(bundle.Rejected, "editor report"):
                    self.check(self.original, chains=changed)

    def test_schema_and_geometry(self):
        for field in (None, "display", "events"):
            log = deepcopy(self.original)
            entry = log if field is None else log["display"] if field == "display" else log["events"][0]
            key = next(iter(entry))
            entry[key] = entry.pop(key)
            with self.subTest(order=field), self.assertRaises(bundle.Rejected):
                self.check(log)
        for field, value in [("primary", 1), ("id", r"\\.\DISPLAY"), ("x", 999999),
                             ("height", 0), ("width", 65536), ("dpi", 481)]:
            log = deepcopy(self.original)
            log["display"][field] = value
            with self.subTest(display=field), self.assertRaisesRegex(bundle.Rejected, "display"):
                self.check(log)
        for field, value in [("slot", False), ("role", "Auditor"), ("action", "insert"),
                             ("elapsed_ms", 46001), ("elapsed_ms", 0), ("x", 2560),
                             ("y", -1), ("x", True), ("y", 12.0)]:
            log = deepcopy(self.original)
            log["events"][1][field] = value
            with self.subTest(event=field, value=value), self.assertRaisesRegex(
                    bundle.Rejected, "replay action|position or time"):
                self.check(log)

    def test_commitment_and_independent_readbacks(self):
        for i, event in enumerate(self.original["events"]):
            log = deepcopy(self.original)
            changed = log["events"][i]
            changed["readback_hash"] = "0" * 64
            with self.subTest(index=i, action=event["action"]):
                with self.assertRaisesRegex(bundle.Rejected, "commitment"):
                    self.check(log)
                # Isolate the content check by supplying a matching commitment
                # directly at this layer. These altered rows are never signed.
                chains = deepcopy(self.chains)
                data = ["swarmos.windows.event.v1", "project", log["display"], changed]
                raw = json.dumps(data, separators=(",", ":")).encode()
                chains["desktop"][i+1]["post_state_hash"] = sha256(raw).hexdigest()
                with self.assertRaisesRegex(bundle.Rejected, "readback|note"):
                    self.check(log, chains=chains)

    def test_modified_or_missing_outputs(self):
        for file in self.project.iterdir():
            original = file.read_bytes()
            file.write_bytes(original + b"\n")
            with self.subTest(file=file.name), self.assertRaises(bundle.Rejected):
                self.check(self.original)
            file.write_bytes(original)
        (self.project / "Agent-3.txt").unlink()
        with self.assertRaises(OSError):
            self.check(self.original)

    def test_utf8_insert_boundaries(self):
        text = "a\u00e9b"
        value = text.encode()
        for prefixes in ([value[:1], value], [value[:2], value], [value[:1], value[:1], value],
                         [value], [value[:3]], [value, value[:1]]):
            events = [("open", sha256(b"").hexdigest())]
            events.extend(("insert", sha256(part).hexdigest()) for part in prefixes)
            events.append(("save", sha256(value).hexdigest()))
            with self.subTest(prefixes=prefixes):
                if prefixes in ([value[:1], value], [value]):
                    native_replay._note(text, events)
                else:
                    with self.assertRaises(bundle.Rejected):
                        native_replay._note(text, events)


if __name__ == "__main__":
    unittest.main()
