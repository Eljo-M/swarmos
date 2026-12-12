# SPDX-License-Identifier: MIT
"""Signed synthetic cross-tool workflows. No apps, accounts or model calls."""
from copy import deepcopy
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from .test_check_queue import Synthetic, q, encode, h
    from .test_check_queue_files import sample
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    from test_check_queue import Synthetic, q, encode, h
    from test_check_queue_files import sample
    from test_check_signatures import SoftwareP256, PLATFORM


class Transfer(Synthetic):
    def fixture(self, expr="120*3", fault=None, *, partial=False):
        self.jobs = [dict(tool="calculator", subject=expr, count=1, after=None),
                     dict(tool="notepad", subject="", count=1, after=0, input="calculator_result")]
        if fault == "unlinked":
            del self.jobs[1]["input"]
        if fault == "wrong text":
            self.jobs[1]["subject"] = "the result"
        if fault == "bad operand":
            self.jobs[0]["subject"] = "1 20*3"
        if fault == "source":
            self.jobs[0]["tool"] = "local"
        rev = self.revision()
        history, records, helper, _, policy, plan = sample(expr)
        self.helper = helper
        d = history["display"]
        entry = encode(["calculator", helper, "approved-once", d])
        assert h(entry) == policy
        rows = [("host.start", "prepared", plan, plan)]
        for op, status, _, out in records[1:]:
            rows.append((op, status, rows[-1][3], out))
        if fault == "calculation":
            event = history["events"][-1]
            event["readback_hash"] = h(b"fake")
            rows[-1] = (*rows[-1][:3], h(encode(["swarmos.windows.event.v1", "calculator", d, event])))
        source = self.record("windows", entry, plan, rows)
        folder = self.base/("windows-"+source["run"])
        (folder/"desktop.json").write_bytes(encode(history))
        text_hash = history["events"][-1]["readback_hash"]
        val = {"120*3":"360", "0-1":"-1","999999*999999":"999998000001","0*12":"0"}[expr]
        accepted = self.accept(rev, 0, source)
        if fault == "inherit":
            rev = self.revision(rev, [[0, accepted["final_hash"]]])
        expires = 1797081212345
        dest_job = h(encode(["queue.job.v1", 1, self.jobs[1]]))
        ref = dict(v=1, revision=rev["final_hash"], source=0, slot=1, evidence=source["final_hash"],
                   acceptance=accepted["final_hash"], job=dest_job, value=text_hash, expires_utc_ms=expires)
        if fault and fault.startswith("ticket."):
            key = fault.partition(".")[2]
            ref[key] = {"slot": True, "source": False, "expires_utc_ms": -1}.get(key, h(b"fake"))
        ticket = self.handoff(accepted["final_hash"], ref, "result")
        step = dict(kind="result", anchor=ticket, revision=rev["run"], source=0, slot=1)
        self.events.append(step)
        if partial:
            return self.finish()
        if fault == "stale":
            rev = self.revision(rev, [[0, accepted["final_hash"]]])
        if fault == "replaced":
            new = self.handoff(accepted["final_hash"], ref, "result")
            self.events.append(dict(step, anchor=new))
        output_id = f"{self.counter+1:032x}"
        name = "Swarm-"+output_id+".txt"
        d = dict(d, primary=True)
        version = "notepad.draft.v1"
        proof = dict(version=version, run=output_id, expires_utc_ms=expires, inventory=[d],
                     display=d, text=text_hash, workspace=h(b"folder"), filename=name,
                     snapshot="Verified.txt", companion=helper, result=ticket["final_hash"])
        if fault and fault.startswith("note."):
            key = fault.partition(".")[2]
            proof[key] = {"expires_utc_ms": expires+10, "inventory":[d,d], "display":dict(d, x=0),
                          "filename":"other", "snapshot":"other", "run":rev["run"]}.get(key, h(b"fake"))
        if fault == "draft":
            text_hash = h(b"the result")
            val = "the result"
            proof["text"] = text_hash
        raw = encode(proof)
        plan = h(raw)
        rows = [("notepad.approve", "prepared", plan, plan),
                ("notepad.open", "observed", plan, h(b"")),
                ("notepad.populate", "observed", h(b""), text_hash),
                ("notepad.show", "observed", text_hash, h(b"where")),
                ("notepad.draft", "observed", h(b"where"), text_hash),
                ("notepad.snapshot", "verified", text_hash, text_hash)]
        policy = encode([version, "fresh-only", "no-save", "no-input", d, helper])
        dest = self.record("windows", policy if fault != "policy" else b"other", plan, rows)
        self.note = self.base/("windows-"+dest["run"])
        (self.note/name).write_bytes(b"edited" if fault == "placeholder" else b"")
        (self.note/"plan.json").write_bytes(raw)
        (self.note/"Verified.txt").write_bytes(b"bad" if fault == "verified" else val.encode())
        result = ticket["final_hash"]
        body = dict(v=1, revision=rev["final_hash"], slot=1, job=dest_job,
                    requires=accepted["final_hash"], evidence=dest["final_hash"], observed_scope=result,
                    summary=h(b"snapshot"), result=result)
        if fault == "scope":
            body["observed_scope"] = h(b"other")
        if fault == "unlink":
            del body["result"]
        accept = self.handoff(dest["final_hash"], body, "accept")
        self.events.append(dict(kind="accept", anchor=accept, revision=rev["run"], slot=1, evidence=dest))
        return self.finish()


class LinkTests(unittest.TestCase):
    def test_strict_profiles(self):
        for expr in ["120*3","0-1","999999*999999","0*12"]:
            for alg in (q.fmt.work.SOFTWARE, PLATFORM):
                with self.subTest(expr=expr,alg=alg), TemporaryDirectory() as tmp:
                    f = Transfer(tmp)
                    if alg == PLATFORM:
                        f.key = SoftwareP256()
                    f.fixture(expr, fault="inherit" if expr == "0*12" else None)
                    out = q.verify(f.base, f.pin, files_with_host=f.helper, algorithm=alg)
                    self.assertTrue(out["complete"] and out["source_files_checked"])
                    self.assertEqual(out["linked_previews_checked"], 1)
                    self.assertEqual(out["linked_outputs_checked"], 1)
                    out = q.verify(f.base, f.pin, links_with_host=f.helper, algorithm=alg)
                    self.assertTrue(out["complete"] and not out["source_files_checked"])
                    self.assertEqual(out["linked_outputs_checked"], 1)

    def test_issued_no_action(self):
        with TemporaryDirectory() as tmp:
            f = Transfer(tmp)
            f.fixture(partial=True)
            out = q.verify(f.base, f.pin, links_with_host=f.helper)
            self.assertEqual(out["linked_previews_checked"], 1)
            self.assertEqual(out["linked_outputs_checked"], 0)
            self.assertFalse(out["complete"])

    def test_signed_substitutions(self):
        errors = ["source","unlinked","wrong text","bad operand","calculation","stale","replaced",
                  "draft","policy","placeholder","verified","scope","unlink"]
        errors += ["ticket."+k for k in "revision source slot evidence acceptance job value expires_utc_ms".split()]
        errors += ["note."+k for k in "version run expires_utc_ms inventory display text filename snapshot companion result".split()]
        for failure in errors:
            with self.subTest(failure=failure), TemporaryDirectory() as tmp:
                f = Transfer(tmp)
                f.fixture(fault=failure)
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin, links_with_host=f.helper)

    def test_external_order_and_scope(self):
        with TemporaryDirectory() as tmp:
            f = Transfer(tmp)
            pin = f.fixture()
            for extra in [{}, dict(links_with_host=h(b"bad")),dict(links_with_host=f.helper,files_with_host=h(b"bad"))]:
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin, **extra)
            for index in range(6):
                changed = deepcopy(pin)
                events = changed["events"]
                if index == 0: events.pop(2)
                if index == 1: events[1],events[2] = events[2],events[1]
                if index == 2: events.append(events[2])
                if index == 3: events[2]["source"] = False
                if index == 4: events[2]["revision"] = "e"*32
                if index == 5: events[0]["jobs"][1]["input"] = None
                f.pin.write_bytes(encode(changed))
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin, links_with_host=f.helper)


if __name__ == "__main__":
    unittest.main()
