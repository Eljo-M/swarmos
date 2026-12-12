# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

if __package__:
    from . import bundle as b
    from .verify import DOMAIN, Frontier
else:
    import bundle as b
    from verify import DOMAIN, Frontier


def digest(value):
    return sha256(value.encode()).hexdigest()


class Teams(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.key = Ed25519PrivateKey.generate()
        self.anchors = {}

    def sign(self, name, events, start, policy="1"*64, plan=None):
        folder = self.root / name
        folder.mkdir(exist_ok=True)
        pub = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()
        nonce = digest(name)
        previous, state, tree = "0"*64, start, Frontier()
        with (folder / "receipts.jsonl").open("wb") as stream:
            for i, (op, status, post) in enumerate(events):
                body = dict(v=1, seq=i, run=name, nonce=nonce, previous=previous, plan_hash=plan or start,
                            policy_proof=policy, rollback_pointer="none", status=status,
                            pre_state_hash=state, post_state_hash=post, tool_invocations=[op],
                            merkle_root=tree.add(bytes.fromhex(post)).hex())
                raw = json.dumps(body).encode()
                msg = dict(body=raw.hex(), alg="Ed25519-SW", public_key=pub,
                           signature=self.key.sign(DOMAIN + raw).hex())
                stream.write(json.dumps(msg).encode() + b"\n")
                previous, state = sha256(raw).hexdigest(), post
        anchor = dict(v=1, run=name, public_key=pub, final_hash=previous, count=len(events), nonce=nonce)
        self.anchors[name] = json.dumps(anchor).encode()
        (folder / "anchor.json").write_bytes(self.anchors[name])
        return previous

    def team(self, n, plans=1):
        self.roles = ["Analyst", "Writer", "Analyst", "Teacher"][:n]
        chat = []
        for attempt in range(plans):
            chat.extend([("team.request", "prepared", digest(f"ask{attempt}")),
                         ("team.plan", "observed", digest(f"plan{attempt}"))])
        for i in range(0, n, 2):
            pair = b.AGENTS[i:min(i+2, n)]
            chat.extend((a+".request", "prepared", digest(a+"?")) for a in pair)
            chat.extend((a+".answer", "observed", digest(a)) for a in reversed(pair))
        chat.extend([("answer.request", "prepared", digest("final")),
                     ("answer.complete", "observed", digest("answer"))])
        self.chat = chat
        self.notes = []
        for i, role in enumerate([""] + self.roles):
            file = f"{i:02d}-{role}.txt" if i else "Answer.txt"
            value = digest(f"agent{i}" if i else "answer")
            self.notes.extend([("save."+file, "prepared", value), ("readback."+file, "verified", value)])

    def inspect(self):
        end = self.sign("chat", self.chat, digest("start"))
        self.sign("windows", self.notes, end, b.EXPORT_POLICY)
        return b.inspect(self.root, b.manifest(self.anchors).upper(), self.roles)

    def test_sizes_retries_reverse_completion_and_repeated_roles(self):
        for n in range(5):
            for plans in range(int(n > 0), 3):
                self.team(n, plans)
                self.assertEqual(self.inspect()["roles"], self.roles)

    def test_correctly_signed_wrong_dispatch(self):
        for i, j in [(2, 3), (3, 4), (4, 8), (8, 10)]:
            self.team(4)
            self.chat[i], self.chat[j] = self.chat[j], self.chat[i]
            with self.assertRaises(b.Rejected):
                self.inspect()

    def test_incomplete_duplicate_and_unplanned(self):
        for variant in ["duplicate", "incomplete", "unplanned", "third_attempt"]:
            self.team(2, {"unplanned": 0, "third_attempt": 3}.get(variant, 1))
            if variant == "duplicate":
                self.chat[4] = self.chat[5]
            if variant == "incomplete":
                self.chat.pop()
            with self.assertRaises(b.Rejected):
                self.inspect()

    def test_swapped_roles_and_substituted_output(self):
        self.team(2)
        self.roles.reverse()
        with self.assertRaises(b.Rejected):
            self.inspect()
        self.team(2)
        for i in (2, 3):
            self.notes[i] = (*self.notes[i][:2], digest("agent2"))
        with self.assertRaises(b.Rejected):
            self.inspect()

    def test_signed_csv_arithmetic(self):
        self.team(0)
        data = b"cost\n1.10\n0.25\n"
        initial = sha256(data).hexdigest()
        with TemporaryDirectory() as folder:
            source = Path(folder) / "values.csv"
            source.write_bytes(data)
            for amount in ("1.35", "1.34"):
                text = f"CSV with header · 2 data rows\nColumn 1 · 0 blank, 2 numeric, sum {amount}\n"
                self.sign("analysis", [("csv.profile", "prepared", initial),
                                       ("csv.aggregate", "observed", digest(text))], initial,
                          plan=digest(json.dumps([initial, "1"*64], separators=(",", ":"))))
                self.assertFalse(self.inspect()["csv_recomputed"])
                pin = b.manifest(self.anchors)
                if amount == "1.35":
                    self.assertTrue(b.inspect(self.root, pin, [], source)["csv_recomputed"])
                else:
                    with self.assertRaises(b.Rejected):
                        b.inspect(self.root, pin, [], source)

    def test_desktop_and_editor(self):
        self.team(1)
        self.roles = ["Analyst"]
        actions = ["focus", "click", "type", "write", "verified"]
        rows = [("x11.agent1."+op, "observed", digest(op)) for op in actions]
        rows.extend([("report.copy", "prepared", digest("verified")),
                     ("report.readback", "verified", digest("report"))])
        self.sign("agent1", rows, digest("agent1"))
        host = [("host.start", "prepared", digest("start"))]
        host.extend(("windows.0.Analyst."+op, status, digest(op)) for op, status in
                    [("open", "observed"), ("insert", "observed"), ("save", "verified")])
        self.sign("desktop", host, digest("start"))
        self.assertTrue(self.inspect()["desktop"])
        self.sign("desktop", host[:-1], digest("start"))
        with self.assertRaises(b.Rejected):
            self.inspect()
        self.sign("desktop", host, digest("start"))
        self.sign("agent1", rows, digest("agent2"))
        with self.assertRaises(b.Rejected):
            self.inspect()
        self.sign("agent1", rows[:2] + [rows[2]]*21 + rows[3:], digest("agent1"))
        with self.assertRaises(b.Rejected):
            self.inspect()

    def test_anchor_pin_bytes_layout_and_mutation(self):
        self.team(0)
        self.inspect()
        pin = b.manifest(self.anchors)
        with self.assertRaises(b.Rejected):
            b.inspect(self.root, "0"*64)
        other = self.root / "more"
        other.touch()
        with self.assertRaises(b.Rejected):
            b.inspect(self.root, pin)
        other.unlink()
        path = self.root / "chat" / "receipts.jsonl"
        path.write_bytes(path.read_bytes().replace(b"Ed25519", b"Ed25518"))
        with self.assertRaises(b.Rejected):
            b.inspect(self.root, pin)
