# SPDX-License-Identifier: MIT
"""Pure offline browser receipt fixtures. No app, TPM, models or network."""
from functools import lru_cache
from pathlib import Path
import json
import os
import struct
from tempfile import TemporaryDirectory
import unittest
import zlib

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from . import check_browser as c
    from .test_check_research import chain
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    import check_browser as c
    from test_check_research import chain
    from test_check_signatures import SoftwareP256, PLATFORM

h,enc=c.digest,c.encode


@lru_cache(maxsize=6)
def image(slot,seq):
    def chunk(kind,raw):
        return struct.pack(">I",len(raw))+kind+raw+struct.pack(">I",zlib.crc32(kind+raw))
    w,d=c.VIEWS[slot]
    pixels=(b"\0"+bytes([slot,seq,200])*w)*d
    return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",w,d,8,2,0,0,0))
            +chunk(b"IDAT",zlib.compress(pixels,1))+chunk(b"IEND",b""))


def source(root,key,studio,mode):
    run="a"*32
    if studio:
        part,slot=[120,80],None
        assets=[]
        folder=root/"code"
        folder.mkdir()
        for name in c.ASSETS:
            data=(c.ROOT/"studio"/name).read_bytes()
            if name=="app.js":
                data=(b'const tray = Object.freeze({"width":120,"depth":80,"height":24,"radius":2.0,"title":"Test"})\n'
                      +data.replace(b"\r\n",b"\n"))
            (folder/name).write_bytes(data)
            assets.append(h(data))
        (folder/"app.test.cjs").write_bytes(b"unused")
        paths=["Organizer.3mf","Handoff.eml","code/app.js","code/index.html","code/style.css","code/app.test.cjs"]
        pins=[h(b"one"),h(b"two"),assets[2],assets[0],assets[1],h(b"unused")]
        data=enc(["swarmos.studio.v1",run,h(b"test"),c.STUDIO,paths,pins])
        policy=c.STUDIO.encode()
        actions=[("studio."+s+".prepare","prepared",h(data)) for s in ("geometry","draft","code")]
        actions += [("studio."+("geometry" if i==0 else "draft" if i==1 else "code")+"."+p,
                     "verified",pins[i]) for i,p in enumerate(paths)]
        actions.append(("studio.complete","verified",pins[-1]))
    else:
        part,slot=None,0
        page=b"<!doctype html><title>Example</title>"
        (root/"01-Writer-page.html").write_bytes(page)
        assets=[h(page)]
        grant=dict(apps=["configured-model"],bytes=262144,cost_micros=0,critical=[],domains=[],
                   expires_utc_ms=1900000000000,roots=["work-"+run],tools=["page"])
        node=dict(id="task-1",agent="Writer-1",needs=[],actions=[dict(tool="page",target="out-1",
              arguments_hash=h(b"write"),assertion=h(b"new-local-file/byte-readback/v1"),critical=False)])
        data=enc(dict(v=1,run=run,revision=0,goal_hash=h(b"sample"),grant=grant,nodes=[node]))
        policy=enc(grant)
        actions=[("work.approve","prepared",h(data)),("work.0.page.prepare","prepared",h(b"task")),
                 ("work.0.page.draft","observed",h(b"answer")),("work.0.page.write","prepared",assets[0]),
                 ("work.0.page.readback","verified",assets[0]),("work.complete","verified",assets[0])]
    previous=h(data)
    rows=[]
    for op,status,post in actions:
        rows.append((op,status,previous,post))
        previous=post
    if mode=="source_approval":
        rows[0]=("unexpected","prepared",h(data),h(data))
    if mode=="source_gap":
        rows[3]=(*rows[3][:2],h(b"unrelated"),rows[3][3])
    if mode=="source_order":
        rows[1]=("work.0.page.draft","observed",*rows[1][2:])
    a,raw=chain(key,run,h(data),policy,rows,None)
    (root/"plan.json").write_bytes(data)
    (root/"receipts.jsonl").write_bytes(raw)
    (root/"anchor.json").write_bytes(enc(a))
    return a,slot,assets,part


def fixture(path,studio=True,mode="",key=None):
    key=key or Ed25519PrivateKey.generate()
    root=Path(path)
    native,folder,pin=root/"source",root/"observations",root/"trusted.json"
    native.mkdir()
    folder.mkdir()
    a,slot,assets,part=source(native,key,studio,mode)
    run="b"*32
    policy=c.policy_bytes()
    if mode=="policy":policy+=b"different"
    manifest=enc([c.PROTOCOL,a,slot,part,assets,c.VIEWS,h(policy)])
    (folder/"plan.json").write_bytes(manifest)
    state=h(manifest)
    rows=[("browser.approve","prepared",a["final_hash"] if mode!="wrong_source" else "f"*64,state)]
    details=[None,None]
    for i in range(3):
        for seat in [1,0]:
            stage=c.STAGES[i]
            label=f"{seat}-{stage}"
            pixels=image(1-seat if mode=="viewport" else seat,i)
            if mode=="bad_crc":
                pixels=pixels[:-1]+b"\1"
            if mode=="duplicate_metadata":
                srgb = b"sRGB\0"
                chunk = struct.pack(">I", 1) + srgb + struct.pack(">I", zlib.crc32(srgb))
                pixels = pixels[:33] + chunk*2 + pixels[33:]
            if i==0:
                phase=dict(stage=stage,title="A" if mode=="title" and seat else "Test")
            elif i==1:
                phase=dict(stage=stage,x=5000 if mode=="click" else 55,y=80)
            else:
                phase=dict(stage=stage,begin_ns=1_000_000,end_ns=6_000_000,
                           overflow=12 if seat else 0,baseline=6 if studio else None,
                           changed=([6,4][seat] if studio else None),document_hash=assets[0],assets=len(assets))
                checks,issues=c.findings(phase,seat,part)
                details[seat]=[h(pixels),checks,issues]
                if mode=="changed":phase["changed"]=8
                if mode=="timing":phase["end_ns"]=12_000_000_000
                if mode=="document":phase["document_hash"]=h(b"unrelated")
            frame=enc([1,seat,c.VIEWS[seat],12000+i,h(pixels),phase])
            (folder/(label+".json")).write_bytes(frame)
            (folder/(label+".png")).write_bytes(pixels)
            rows.append((f"browser.{seat}.{stage}","observed",state,h(frame)))
            state=h(frame)
    summary=enc([1,run,a["run"],assets[0],6 if mode=="overlap" else 5,details])
    (folder/"summary.json").write_bytes(summary)
    rows.append(("browser.finish","verified",state,h(summary)))
    if mode=="signer":key=Ed25519PrivateKey.generate()
    if mode=="order":rows[1],rows[2]=rows[2],rows[1]
    anchor,raw=chain(key,run,h(manifest),policy,rows,mode)
    (folder/"anchor.json").write_bytes(enc(anchor))
    (folder/"receipts.jsonl").write_bytes(raw)
    pin.write_bytes(enc(dict(anchor=anchor,source_anchor=a,slot=slot,assets=assets,part=part)))
    return folder,pin,native


class TestBrowser(unittest.TestCase):
    def test_independently_pinned_profiles(self):
        for studio in [True,False]:
            for algo in (PLATFORM,c.work.SOFTWARE):
                with TemporaryDirectory() as root,self.subTest(studio=studio,algo=algo):
                    folder,pin,native=fixture(root,studio,key=SoftwareP256() if algo==PLATFORM else None)
                    r=c.verify(folder,pin,source_folder=native,algorithm=algo)
                    self.assertEqual(r["measured_overlap_ms"],5)
                    self.assertEqual(r["overflow_issues"],1)
                    self.assertTrue(r["source_chain_checked"] and r["complete"])
                    self.assertFalse(r["hardware_attested"])
                    self.assertFalse(c.verify(folder,pin,algorithm=algo)["source_bytes_checked"])
                    other=c.work.SOFTWARE if algo==PLATFORM else PLATFORM
                    with self.assertRaises(c.work.Rejected):c.verify(folder,pin,algorithm=other)

    def test_signed_inconsistencies_rejected(self):
        for mode in ("source_approval","source_gap","source_order"):
            for studio in (True,False):
                with self.subTest(mode=mode,studio=studio),TemporaryDirectory() as tmp:
                    folder,pin,native=fixture(tmp,mode=mode,studio=studio)
                    with self.assertRaises(c.work.Rejected):c.verify(folder,pin,source_folder=native)
        for mode in ("viewport","bad_crc","duplicate_metadata","wrong_source","title","click","changed","timing","document","overlap",
                     "policy","signer","order","flow","merkle","rollback","previous","tool"):
            with self.subTest(mode=mode),TemporaryDirectory() as tmp:
                folder,pin,native=fixture(tmp,mode=mode)
                with self.assertRaises(c.work.Rejected):c.verify(folder,pin,source_folder=native)

    def test_changes_after_signature(self):
        for field in ("anchor","source_anchor","assets","slot","part","extra","swap","added","aliased",
                      "plan.json","summary.json","receipts.jsonl","1-loaded.json","0-interaction.png",
                      "source/code/app.js","source/code/index.html","source/anchor.json","source/receipts.jsonl"):
            with self.subTest(field=field),TemporaryDirectory() as tmp:
                folder,pin,native=fixture(tmp)
                obj=json.loads(pin.read_bytes())
                if field in ("anchor","source_anchor"):
                    obj[field]["nonce"]="11"*32
                elif field=="assets":obj["assets"].reverse()
                elif field=="slot":obj["slot"]=True
                elif field=="part":obj["part"]=[120,90]
                elif field=="extra":obj["unexpected"]=True
                elif field=="added":(folder/"added").write_bytes(b"unknown")
                elif field=="aliased":os.link(folder/"1-checked.png",native/"copy.png")
                elif field=="swap":
                    x,y=folder/"0-checked.png",folder/"1-checked.png"
                    a,b=x.read_bytes(),y.read_bytes()
                    x.write_bytes(b)
                    y.write_bytes(a)
                else:
                    p=(Path(tmp) if field.startswith("source/") else folder)/field
                    p.write_bytes(p.read_bytes()+b"x")
                pin.write_bytes(enc(obj))
                with self.assertRaises(c.work.Rejected):c.verify(folder,pin,source_folder=native)

    def test_refuse_untrusted_pin_inside_either_recording(self):
        with TemporaryDirectory() as tmp:
            folder,pin,native=fixture(tmp)
            for base in (folder,native):
                bad=base/"review.json"
                bad.write_bytes(pin.read_bytes())
                with self.assertRaises(c.work.Rejected):c.verify(folder,bad,source_folder=native)
                bad.unlink()


if __name__=="__main__":
    unittest.main()
