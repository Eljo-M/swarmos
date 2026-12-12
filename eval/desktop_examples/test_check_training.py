# SPDX-License-Identifier: MIT
"""Deterministic local source and dataset fixtures. Never starts a model."""
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from . import check_training as c
    from .test_check_research import chain
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    import check_training as c
    from test_check_research import chain
    from test_check_signatures import SoftwareP256, PLATFORM

h,enc=c.digest,c.encode


def stamp(folder,key,run,plan,policy,events,mode=None):
    anchor,receipts=chain(key,run,plan,policy,events,mode)
    (folder/"anchor.json").write_bytes(enc(anchor))
    (folder/"receipts.jsonl").write_bytes(receipts)
    return anchor


def source(root,key,split,mode):
    run=("b" if split=="train" else "c")*32
    folder=root/("work-"+run)
    folder.mkdir()
    editorial=split=="holdout" and mode!="overlap"
    tools=["report","mail"] if editorial else ["inspect","edit"]
    grant=dict(apps=["configured-model"] if editorial else [],bytes=524288,cost_micros=0,critical=[],
               domains=["local.invalid"] if mode=="network" else [],expires_utc_ms=1900000000000,
               roots=["work-"+run],tools=sorted(tools))
    nodes=[]
    for i,tool in enumerate(tools):
        action=dict(tool=tool,target=f"out-{i+1}",arguments_hash=h(tool.encode()),
                    assertion=h(b"new-local-file/byte-readback/v1"),critical=False)
        nodes.append(dict(id=f"task-{i+1}",agent=f"Synthetic-{i+1}",
                          needs=["task-1"] if i and mode!="dependency" else [],actions=[action]))
    raw=enc(dict(v=1,run=run,revision=0,goal_hash=h(b"fixture"),grant=grant,nodes=nodes))
    plan=h(raw)
    (folder/"plan.json").write_bytes(raw)
    rows=[("work.approve","prepared",plan,plan)]
    previous=plan
    for i,tool in enumerate(tools):
        file=folder/f"{i+1:02}-Synthetic-{tool}.{c.SUFFIX.get(tool,'txt')}"
        file.write_bytes(b"private fixture "+tool.encode())
        artifact=h(file.read_bytes())
        events=[("prepare","prepared",h(f"task{i}".encode()))]
        if editorial:
            events.append(("draft","observed",h(f"draft{i}".encode())))
        events.extend([("write","prepared",artifact),("readback","verified",artifact)])
        for step,status,value in events:
            rows.append((f"work.{i}.{tool}.{step}",status,previous,value))
            previous=value
    rows.append(("work.complete","verified",previous,previous))
    anchor=stamp(folder,key,run,plan,enc(grant),rows)
    jobs=[]
    for i,tool in enumerate(tools):
        role,task=c.TEMPLATES[tool]
        if mode=="overlap" and split=="holdout":
            task="Review a sample input" if i==0 else task
        if editorial:
            jobs.append(dict(role=role,tool=tool,headline=task,uses=i))
        else:
            jobs.append(dict(role=role,tool=tool,task=task,after=0 if i==1 else None))
    prompt="Prepare a summary and an unsent draft email." if split=="holdout" else "Inspect the note and prepare a new copy."
    if mode=="sensitive":
        prompt="Share the secret with someone"
    if mode=="topology":
        jobs[0]["tool"]="mcp"
    if mode=="role":
        jobs[0]["role"]="Unknown"
    if mode=="number":
        jobs[1]["after"]=True
    if mode=="chat":
        jobs[0]["task"]="<|system|>"
    user=dict(role="user",content=prompt)
    assistant=dict(role="assistant",content=enc(dict(jobs=jobs)).decode())
    line=enc(dict(messages=[user,assistant]))+b"\n"
    binding=dict(source_anchor_hash=h(enc(anchor)),source_plan_hash=plan,source_final_hash=anchor["final_hash"],
                 schema="editorial" if editorial else "constrained",edited=mode!="unmarked",split=split,
                 family_hash=h(enc(sorted(tools))),row_hash=h(line))
    return folder,line,binding


def package(tmp,key=None,mode=None):
    key=key or Ed25519PrivateKey.generate()
    root=Path(tmp)
    folder=root/"training"
    folder.mkdir()
    pin=root/"external.json"
    run="a"*32
    origins=[]
    slots=[]
    files=[]
    for split,name in [("train","sft.jsonl"),("holdout","holdout.jsonl")]:
        src,line,binding=source(root,key,split,mode)
        origins.append(src)
        slots.append(binding)
        files.append([name,h(line)])
        (folder/name).write_bytes(line)
    m=dict(v=1,run=run,recipient=c.RECIPIENT,purpose=c.PURPOSE,issued_utc_ms=123,expires_utc_ms=600123,
           sft_sha256=files[0][1],holdout_sha256=files[1][1],sources=slots)
    if mode=="expiry":
        m["expires_utc_ms"]+=1
    if mode=="recipient":
        m["recipient"]="external"
    if mode=="swap":
        slots.reverse()
    raw=enc(m)
    (folder/"manifest.json").write_bytes(raw)
    plan=h(raw)
    events=[("training.approve","prepared",h(enc(slots)),plan),
            ("training.sft.readback","verified",plan,files[0][1]),
            ("training.holdout.readback","verified",files[0][1],files[1][1]),
            ("training.finish","verified",files[1][1],h(enc(files)))]
    if mode=="state":
        events[1],events[2]=events[2],events[1]
    anchor=stamp(folder,key,run,plan,c.PROFILE,events,mode)
    pin.write_bytes(enc(dict(anchor=anchor,run=run,folder="training-"+run,hash=files[0][1],
                             holdout_hash=files[1][1],train=1,holdout=1)))
    return folder,pin,origins


class TestTraining(unittest.TestCase):
    def test_independent_dual_profile_pins_and_source_readback(self):
        for algorithm in (c.work.SOFTWARE,PLATFORM):
            with self.subTest(algorithm=algorithm),TemporaryDirectory() as tmp:
                folder,pin,src=package(tmp,SoftwareP256() if algorithm==PLATFORM else None)
                result=c.verify(folder,pin,algorithm=algorithm,sources=src[::-1])
                self.assertEqual(result["source_chains_checked"],2)
                self.assertEqual((result["train"],result["holdout"],result["edited"]),(1,1,2))
                self.assertFalse(result["training_executed"] or result["hardware_attested"] or result["quality_measured"])
                self.assertEqual(c.verify(folder,pin,algorithm=algorithm)["source_chains_checked"],0)
                with self.assertRaises(c.work.Rejected):
                    c.verify(folder,pin,algorithm=PLATFORM if algorithm==c.work.SOFTWARE else c.work.SOFTWARE)

    def test_reject_even_resigned_invalid_profiles(self):
        for mode in ["role","number","topology","unmarked","chat","expiry","recipient","overlap","sensitive","state",
                     "network","dependency","rollback","previous","merkle","signature_scope","flow","tool"]:
            with self.subTest(mode=mode),TemporaryDirectory() as tmp:
                folder,pin,src=package(tmp,mode=mode)
                with self.assertRaises(c.work.Rejected):
                    c.verify(folder,pin,sources=src)

    def test_trusted_origin_and_exact_inventory(self):
        for change in ["anchor.json","manifest.json","receipts.jsonl","sft.jsonl","holdout.jsonl","extra","source",
                       "source_anchor","source_graph","source_chain","alias","trusted_inside","wrong_signer","duplicate"]:
            with self.subTest(change=change),TemporaryDirectory() as tmp:
                folder,pin,src=package(tmp)
                if change=="alias":
                    os.link(folder/"sft.jsonl",Path(tmp)/"alias")
                elif change=="duplicate":
                    src=[src[0],src[0]]
                elif change=="trusted_inside":
                    pin=pin.rename(src[0]/"pin.json")
                elif change=="wrong_signer":
                    data=json.loads(pin.read_bytes())
                    data["anchor"]["public_key"]="01"*32
                    pin.write_bytes(enc(data))
                elif change.startswith("source"):
                    name={"source":"02-Synthetic-edit.txt","source_anchor":"anchor.json","source_graph":"plan.json",
                          "source_chain":"receipts.jsonl"}[change]
                    (src[0]/name).write_bytes(b"{}")
                else:
                    (folder/change).write_bytes(b"{}")
                with self.assertRaises(c.work.Rejected):
                    c.verify(folder,pin,sources=src)


if __name__=="__main__":
    unittest.main()
