# SPDX-License-Identifier: MIT
"""Verify the recorded Windows event commitments against a separately provided pin."""
from pathlib import Path
from hashlib import sha256
from io import BytesIO
import json
import sys

HERE=Path(__file__).resolve().parent
sys.path.insert(0,str(HERE.parent/'receipt_verifier'))
from bundle import manifest
from verify import require, verify

def digest(data):
    return sha256(data).hexdigest()

def check(root, pin):
    names=['agent1','agent2','agent3','analysis','chat','desktop','windows']
    anchors={name:(root/'chains'/name/'anchor.json').read_bytes() for name in names}
    require(manifest(anchors)==pin.lower(),'Unexpected anchor bytes')
    chains={}
    for name in names:
        anchor=json.loads(anchors[name])
        stream=(root/'chains'/name/'receipts.jsonl').read_bytes()
        verify(BytesIO(stream),**anchor)
        chains[name]=[json.loads(bytes.fromhex(json.loads(r)['body'])) for r in stream.splitlines()]
    data=json.loads((root/'desktop.json').read_bytes())
    records=chains['desktop']
    require(data['version']==1 and data['mode']=='project','Wrong workflow')
    require(len(data['events'])+1==len(records) and records[0]['tool_invocations']==['host.start'],'Trace length')
    outputs=['Table.tsv','Checks.txt','Agent-3.txt']
    seen=set()
    last=0
    roles=['Analyst','Auditor','Analyst']
    display=data['display']
    for event,signed in zip(data['events'],records[1:]):
        payload=['swarmos.windows.event.v1','project',display,event]
        require(digest(json.dumps(payload,separators=(',',':')).encode())==signed['post_state_hash'],'Event commitment')
        i=event['slot']
        op=event['action']
        require(0<=i<=2 and event['role']==roles[i] and i not in seen,'Wrong worker')
        require(signed['tool_invocations']==[f'windows.{i}.{roles[i]}.{op}'],'Mismatched action')
        require(last<=event['elapsed_ms']<=46000,'Reversed clock')
        last=event['elapsed_ms']
        for axis,size in [('x','width'),('y','height')]:
            require(display[axis]<=event[axis]<display[axis]+display[size],'Wrong work area')
        if op=='save':
            require(signed['status']=='verified' and digest((root/'outputs'/outputs[i]).read_bytes())==event['readback_hash'],'Changed file')
            seen.add(i)
    require(len(seen)==3,'Unfinished work')
    for record in chains['windows']:
        tool=record['tool_invocations'][0]
        if tool.startswith('readback.'):
            name=tool[len('readback.'):]
            require(name in ('01-Analyst.txt','02-Auditor.txt','03-Analyst.txt','Answer.txt'),'Unknown file')
            require(record['post_state_hash']==digest((root/'outputs'/name).read_bytes()),'Changed note')
    require(digest((root/'source.csv.txt').read_bytes())==chains['analysis'][0]['pre_state_hash'],'Changed source')
    return dict(chains=len(names),records=sum(map(len,chains.values())),desktop_targets=len(data['events']),saved=len(seen),answer_accuracy_checked=False)

if __name__=='__main__':
    if len(sys.argv)!=2:
        raise SystemExit('Supply the independent anchor manifest SHA-256')
    print(json.dumps(check(HERE/'mixed17',sys.argv[1])))
