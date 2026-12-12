# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

from contextlib import closing, redirect_stderr, redirect_stdout
from hashlib import sha256
from io import BytesIO, StringIO
import json
import sqlite3
from threading import Barrier
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

if __package__:
    from .capture import tree
    from .verify import Frontier, MAX_LINE, Rejected, consume, main, parse, verify
else:
    from capture import tree
    from verify import Frontier, MAX_LINE, Rejected, consume, main, parse, verify


def digest(value):
    return sha256(value.encode()).hexdigest()


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.key = Ed25519PrivateKey.generate()
        self.public = self.key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()

    def batch(self, edit=None, domain=b"SwarmOS/receipt/v1\0", *, run="proof-A", challenge="challenge",
              plan="plan", policy="policy", operation="capture"):
        states = [digest(str(i)) for i in range(6)]
        previous = "0" * 64
        lines = []
        for seq in range(5):
            body = dict(v=1, run=run, seq=seq, nonce=digest(challenge),
                        plan_hash=digest(plan), pre_state_hash=states[seq],
                        post_state_hash=states[seq+1], tool_invocations=[operation],
                        policy_proof=digest(policy), rollback_pointer="none",
                        previous=previous, merkle_root=tree(states[1:seq+2]), status="observed")
            if seq == 1 and edit:
                body.update(edit)
            # Space, indentation and insertion order are part of the signed bytes.
            raw = json.dumps(body, indent=1).encode()
            previous = sha256(raw).hexdigest()
            lines.append(json.dumps(dict(alg="Ed25519-SW", public_key=self.public,
                                         body=raw.hex(), signature=self.key.sign(domain + raw).hex())).encode())
        return lines, dict(public_key=self.public, final_hash=previous, nonce=digest(challenge),
                           run=run, count=5, v=1)

    def check(self, lines, pin):
        return verify(BytesIO(b"\r\n".join(lines)), **pin)

    def test_exact_bytes(self):
        lines, pin = self.batch()
        self.assertEqual(self.check(lines, pin)["records"], 5)
        obj = json.loads(lines[1])
        obj["body"] = json.dumps(json.loads(bytes.fromhex(obj["body"]))).encode().hex()
        lines[1] = json.dumps(obj).encode()
        with self.assertRaisesRegex(Rejected, "signature"):
            self.check(lines, pin)

    def test_signed_inconsistencies(self):
        for k, v in [("seq", True), ("seq", 2), ("v", 1.0), ("run", "x"),
                     ("previous", digest("bad")), ("merkle_root", digest("bad")),
                     ("pre_state_hash", digest("bad")), ("post_state_hash", "AA" * 32),
                     ("nonce", digest("other")), ("plan_hash", digest("other")),
                     ("status", "success"), ("rollback_pointer", "\n"), ("policy_proof", "x"),
                     ("tool_invocations", []), ("tool_invocations", [1]),
                     ("tool_invocations", ["a"]*9), ("tool_invocations", ["a"*257]),
                     ("rollback_pointer", "a"*257), ("rollback_pointer", "a"*16500),
                     ("tool_invocations", ["a\u200bb"]), ("extra", "value")]:
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check(*self.batch({k: v}))

    def test_anchors(self):
        lines, pin = self.batch()
        for k, v in [("public_key", digest("other")), ("public_key", "01" + "00"*31),
                     ("nonce", digest("other")), ("run", "x"), ("count", True),
                     ("final_hash", digest("other")), ("count", 4), ("count", 6), ("v", True)]:
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check(lines, pin | {k: v})
        with self.assertRaises(Rejected):
            self.check(*self.batch(domain=b"SwarmOS/receipt/v2\0"))

    def test_review_pins_are_independent_of_valid_signatures(self):
        lines, pin = self.batch({"policy_proof": digest("second policy")})
        self.assertTrue(self.check(lines, pin)["verified"])
        self.assertTrue(self.check(lines, pin | {"plan_sha256": digest("plan")})["verified"])
        with self.assertRaisesRegex(Rejected, "reviewed policy"):
            self.check(lines, pin | {"policy_sha256": digest("policy")})
        for field in ("plan_sha256", "policy_sha256"):
            for invalid in ("", "0"*63, digest("policy").upper(), False, 0):
                with self.subTest(field=field, value=invalid), self.assertRaisesRegex(Rejected, "hex field"):
                    self.check(lines, pin | {field: invalid})

    def test_cli_review_precedes_single_use_acceptance(self):
        lines, pin = self.batch()
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            proof, anchor, ledger = (root / name for name in ("run.jsonl", "anchor.json", "seen.sqlite"))
            proof.write_bytes(b"\n".join(lines))
            anchor.write_text(json.dumps(pin), encoding="utf-8")

            def invoke(plan, policy):
                out, err = StringIO(), StringIO()
                with redirect_stdout(out), redirect_stderr(err):
                    code = main([str(proof), "--anchor", str(anchor), "--nonce", pin["nonce"],
                                 "--plan-sha256", plan, "--policy-sha256", policy,
                                 "--consume-in", str(ledger)])
                self.assertEqual((err if code == 0 else out).getvalue(), "")
                return code, json.loads((out if code == 0 else err).getvalue())

            plan, policy = digest("plan"), digest("policy")
            for kind, inputs in [("plan", (digest("other"), policy)),
                                 ("policy", (plan, digest("other")))]:
                with self.subTest(kind=kind):
                    self.assertEqual(invoke(*inputs), (1, dict(verified=False,
                                     reason=f"reviewed {kind} digest mismatch")))
                    self.assertFalse(ledger.exists())
            code, result = invoke(plan, policy)
            self.assertEqual(code, 0)
            self.assertTrue(result["verified"] and result["consumed"])
            self.assertEqual(result["reviewed_plan_sha256"], plan)
            self.assertEqual(result["reviewed_policy_sha256"], policy)
            self.assertEqual(invoke(plan, policy), (1, dict(verified=False, reason="challenge already consumed")))
            with closing(sqlite3.connect(ledger)) as db:
                self.assertEqual(db.execute("SELECT nonce,digest FROM consumed").fetchall(),
                                 [(pin["nonce"], pin["final_hash"])])

    def test_stream_edits(self):
        lines, pin = self.batch()
        for bad in [[], lines[:-1], lines[::-1], lines[1:], lines + lines,
                    lines[:2]+lines[1:], [lines[0], b""] + lines[1:], [b"x" * (MAX_LINE + 1)]]:
            with self.assertRaises(Rejected):
                self.check(bad, pin)

    def test_envelope(self):
        lines, pin = self.batch()
        for k, v in [("signature", "00"*64), ("alg", "none"), ("public_key", digest("other")),
                     ("body", "0"), ("body", "FF"), ("signature", "ab " * 64)]:
            changed = json.dumps(json.loads(lines[0]) | {k: v}).encode()
            with self.subTest(field=k), self.assertRaises(Rejected):
                self.check([changed] + lines[1:], pin)
        for raw in [b'{"x":1,"x":2}', b'{"x":1,"\xff":2}', b'{"x":1,"\\u0078":2}']:
            with self.assertRaises(Rejected):
                parse(raw, {"x"})

    def test_frontier(self):
        frontier, leaves = Frontier(), []
        for size in range(1, 258):
            leaves.append(digest(str(size)))
            self.assertEqual(tree(leaves), frontier.add(bytes.fromhex(leaves[-1])).hex())
            self.assertEqual(len(frontier.trees), size.bit_count())

    def test_concurrent_consumption(self):
        with TemporaryDirectory() as tmp:
            db = Path(tmp) / "ledger.sqlite"
            def attempt(i):
                try:
                    consume(db, digest("same challenge"), digest(str(i)))
                    return 1
                except Rejected:
                    return 0
            with ThreadPoolExecutor(max_workers=8) as pool:
                self.assertEqual(sum(pool.map(attempt, range(16))), 1)
            self.assertEqual(attempt(17), 0)
            consume(db, digest("new challenge"), digest("new run"))

    def test_distinct_signed_runs_race_and_reopen(self):
        # Both runs use the same signer and operation names. A fresh challenge
        # belongs to one run even when its sibling is submitted concurrently.
        a, b = [self.batch(run=name, challenge=name) for name in ("agent-A", "agent-B")]
        with TemporaryDirectory() as tmp:
            db = Path(tmp) / "proofs.sqlite"
            cases = [(a[0], b[1]), (b[0], a[1]), a, b, b, a, a, b]
            start = Barrier(len(cases), timeout=20)

            def accept(pair):
                lines, pin = pair
                start.wait()
                try:
                    report = self.check(lines, pin)
                except Rejected:
                    return "pin mismatch"
                try:
                    consume(db, pin["nonce"], report["final_hash"])
                except Rejected as error:
                    self.assertIn("already consumed", str(error))
                    return "replay"
                return report["run"]

            # Crossed bodies and anchors must never burn either challenge.
            with ThreadPoolExecutor(max_workers=len(cases)) as pool:
                outcomes = list(pool.map(accept, cases))
            self.assertEqual(outcomes[:2], ["pin mismatch"] * 2)
            self.assertCountEqual(outcomes[2:], ["agent-A", "agent-B"] + ["replay"] * 4)
            connection = sqlite3.connect(db)
            try:
                rows = connection.execute("SELECT nonce, digest FROM consumed").fetchall()
            finally:
                connection.close()
            self.assertCountEqual(rows, [(p["nonce"], p["final_hash"]) for _, p in (a, b)])
            for _, pin in (a, b):
                with self.assertRaisesRegex(Rejected, "already consumed"):
                    consume(db, pin["nonce"], pin["final_hash"])


if __name__ == "__main__":
    unittest.main()
