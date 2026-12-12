# SPDX-License-Identifier: MIT
"""Generated offline fixtures. No captures, WebView, model or network access."""
from pathlib import Path
from tempfile import TemporaryDirectory
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from copy import deepcopy
import unittest
if __package__:
    from . import check_queue as q
    from .test_check_research import chain, encode, h
else:
    import check_queue as q
    from test_check_research import chain, encode, h

PLAN = b"queue.v1/unaltered-clauses/no-history/no-action/review-required"
HAND = b"queue.handoff.v1/local/one-observation/explicit-acceptance/no-content-no-grant"
LOCAL = b"local-search/v1;fixed-local;picker-only;attributes;deny-links;read-only;no-network"

class Synthetic:
    def __init__(self, tmp, fault=None):
        self.key = Ed25519PrivateKey.generate()
        self.counter = 0
        self.base = Path(tmp)/"evidence"
        self.base.mkdir()
        self.pin = Path(tmp)/"pin.json"
        self.events = []
        self.fault = fault
        self.source = None
        self.jobs = [dict(tool="notepad", subject="Review sample Δ", count=1, after=None),
                     dict(tool="local", subject="invoice", count=1, after=0)]
        self.proposal = dict(goal="Open Notepad and type Review sample Δ then find local files named invoice",
                         model="Fixture", workers=1,
                         jobs=[dict(self.jobs[0], task="Open Notepad and type Review sample Δ"),
                               dict(self.jobs[1], task="find local files named invoice")])

    def record(self, prefix, policy, plan, rows, body=None, fault=None):
        self.counter += 1
        run = f"{self.counter:032x}"
        a, data = chain(self.key,run,plan,policy,rows,fault)
        dest = self.base/(prefix+"-"+run)
        dest.mkdir()
        (dest/"anchor.json").write_bytes(encode(a))
        (dest/"receipts.jsonl").write_bytes(data)
        if body is not None:
            (dest/"commitments.json").write_bytes(encode(body))
        return a

    def handoff(self, before, body, kind):
        if self.fault=="policy": policy=b"other"
        else: policy=HAND
        literal=encode(body)
        plan=h(literal)
        name="queue."+kind
        after=h(encode([name,f"{self.counter+1:032x}",plan,before]))
        if self.fault=="badpost":after=h(b"wrong")
        if self.fault=="badpre":before=h(b"wrong")
        return self.record("handoff",policy,plan,[(name,"observed",before,after)],body)

    def propose(self):
        plan=h(b"goal")
        asked=h(b"req")
        answer=h(b"reply")
        reviewed=q.proposal_commitment(self.proposal)
        rows=[("queue.propose","prepared",plan,asked),("queue.response","observed",asked,answer),
              ("queue.review","prepared",answer,reviewed)]
        if self.fault=="skip":rows[1]=("queue.skip","observed",asked,answer)
        self.source=self.record("queue",PLAN,plan,rows,fault=self.fault)

    def revision(self,previous=None,accepted=None):
        origin=self.source and self.source["final_hash"]
        before=previous["final_hash"] if previous else origin
        body=dict(v=1,origin=origin,previous=before,accepted=accepted or [],
                  jobs=[h(encode(["queue.job.v1",i,v])) for i,v in enumerate(self.jobs)])
        if self.fault=="parent": body["previous"]=h(b"other")
        if self.fault=="origin": body["origin"]=None
        if self.fault=="omitted": body["jobs"].pop()
        if self.fault=="unexpected": body["subject"]="hidden"
        a=self.handoff(before or q.MANUAL,body,"revision")
        self.events.append(dict(kind="revision",anchor=a,jobs=deepcopy(self.jobs)))
        return a

    def notepad(self):
        plan=h(b"note")
        text=h(self.jobs[0]["subject"].encode())
        if self.fault=="notepad":text=h(b"switched draft")
        rows=[("notepad.approve","prepared",plan,plan),
              ("notepad.open","observed",plan,h(b"")),
              ("notepad.populate","observed",h(b""),text),
              ("notepad.draft","observed",text,text),
              ("notepad.snapshot","verified",text,text)]
        if self.fault=="failed":rows[-1]=("notepad.snapshot","failed",text,text)
        return self.record("windows",b"dummy",plan,rows)

    def local(self):
        plan=h(b"find")
        rows=[("local.find","prepared",h(b"pending"),plan),
              ("local.find","observed",plan,h(b"results"))]
        return self.record("find",LOCAL,plan,rows)

    def accept(self,rev,i,observed,requires=None):
        job=self.jobs[i]
        body=dict(v=1,slot=i,revision=rev["final_hash"],
                  job=h(encode(["queue.job.v1",i,job])),requires=requires,
                  evidence=observed["final_hash"],
                  observed_scope=h(("queue.result.v1/"+job["tool"]+"/1/"+job["subject"]).encode()),
                  summary=h(b"fixture summary"))
        if self.fault in ("job","revision","evidence","observed_scope","requires"):
            body[self.fault]=h(b"switched")
        if self.fault=="truthy":body["slot"]=bool(i)
        if self.fault=="invaliddigest":body["summary"]="A"*64
        a=self.handoff(observed["final_hash"],body,"accept")
        self.events.append(dict(kind="accept",anchor=a,revision=rev["run"],slot=i,evidence=observed))
        return a

    def finish(self):
        pin=dict(v=1,source=self.source,events=self.events)
        if self.source: pin["proposal"]=self.proposal
        self.pin.write_bytes(encode(pin))
        return pin

    def build(self):
        self.propose()
        rev=self.revision()
        note=self.notepad()
        a=self.accept(rev,0,note)
        new=self.revision(rev,[[0,a["final_hash"]]])
        if self.fault=="signer":self.key=Ed25519PrivateKey.generate()
        self.accept(new,1,self.local(),a["final_hash"])
        return self.finish()


class Tests(unittest.TestCase):
    def test_full_and_redacted(self):
        with TemporaryDirectory() as tmp:
            f=Synthetic(tmp)
            p=f.build()
            r=q.verify(f.base,f.pin)
            self.assertTrue(r["complete"] and r["revision_subjects_recomputed"] and r["proposal_contents_bound"])
            for ev in p["events"]:
                if ev["kind"]=="revision":
                    ev["jobs"]=[q.projection(job,i) for i,job in enumerate(ev["jobs"])]
            del p["proposal"]
            f.pin.write_bytes(encode(p))
            r=q.verify(f.base,f.pin)
            self.assertTrue(r["complete"])
            self.assertFalse(r["revision_subjects_recomputed"] or r["proposal_contents_bound"])

    def test_manual_and_partial(self):
        with TemporaryDirectory() as tmp:
            f=Synthetic(tmp);rev=f.revision()
            f.accept(rev,0,f.notepad());f.finish()
            r=q.verify(f.base,f.pin)
            self.assertEqual(r["accepted_slots"],[0])
            self.assertFalse(r["complete"] or r["proposal_signed"])

    def test_signed_invalid(self):
        for fault in ["policy","badpre","badpost","skip","merkle","flow","tool","signature_scope",
                      "rollback","previous","parent","origin","unexpected","omitted","notepad",
                      "failed","job","revision","evidence","observed_scope","requires","truthy",
                      "invaliddigest","signer"]:
            with self.subTest(fault=fault),TemporaryDirectory() as tmp:
                f=Synthetic(tmp,fault);f.build()
                with self.assertRaises(q.Rejected):
                    q.verify(f.base,f.pin)

    def test_pin_substitutions(self):
        with TemporaryDirectory() as tmp:
            f=Synthetic(tmp);original=f.build()
            for fault in range(16):
                with self.subTest(fault=fault):
                    p=deepcopy(original);e=p["events"]
                    if fault==0:e[0]["jobs"][0]["subject"]="other"
                    if fault==1:e[1]["evidence"]=e[3]["evidence"]
                    if fault==2:e[3]["revision"]=e[0]["anchor"]["run"]
                    if fault==3:e.append(e[-1])
                    if fault==4:e[1],e[3]=e[3],e[1]
                    if fault==5:e[1]["slot"]=True
                    if fault==6:e[2]["jobs"][1]["after"]=None
                    if fault==7:e[2]["jobs"][1]["after"]=1
                    if fault==8:e[0]["jobs"][0]["tool"]="approval"
                    if fault==9:p["proposal"]["model"]="other"
                    if fault==10:p["proposal"]["goal"]="other"
                    if fault==11:p["source"]["final_hash"]="0"*64
                    if fault==12:p["source"]["run"]="../other"
                    if fault==13:e[3]["evidence"]["count"]=3
                    if fault==14:del e[1]
                    if fault==15:del e[2]
                    f.pin.write_bytes(encode(p))
                    with self.assertRaises(q.Rejected):
                        q.verify(f.base,f.pin)

    def test_mutated_files(self):
        with TemporaryDirectory() as tmp:
            f=Synthetic(tmp);f.build()
            for item in f.base.glob("*/*"):
                with self.subTest(name=str(item)):
                    old=item.read_bytes()
                    item.write_bytes(old[:len(old)//2]+b"!"+old[len(old)//2+1:])
                    with self.assertRaises(q.Rejected):
                        q.verify(f.base,f.pin)
                    item.write_bytes(old)
            f.pin.write_bytes(b'{"v":1,"v":2}')
            with self.assertRaises(q.Rejected):
                q.verify(f.base,f.pin)

if __name__=="__main__":unittest.main()
