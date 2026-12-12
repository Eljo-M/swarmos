# SPDX-License-Identifier: MIT
"""Isolated deterministic content with fresh ephemeral software signing keys. No model calls."""
import json
from pathlib import Path
import tempfile
import unittest
from hashlib import sha256
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from .check_work import verify
else:
    from check_work import verify


def encoded(v):
    return json.dumps(v,ensure_ascii=False,separators=(',',':'),sort_keys=True).encode()

def h(v):
    return sha256(v).hexdigest()

def fixture(root, mode='complete', *, key=None):
    folder = root / 'work-test'
    folder.mkdir()
    key=key or Ed25519PrivateKey.generate()
    pub=key.public_key().public_bytes_raw().hex()
    nonce=h(b'n')
    products=[('Analyst','table','tsv',b'column\tblank\tnumeric\tsum\n1\t0\t1\t2\n'),
              ('Writer','report','md',b'# Synthetic fixture\n\nTotal 2\n')]
    grant=dict(roots=['work-test'],domains=[],apps=['configured-model'],tools=['report','table'],critical=[],
               cost_micros=0,bytes=524288,expires_utc_ms=1900000000000)
    nodes=[]
    files=[]
    for i,(role,tool,ext,body) in enumerate(products,1):
        filename=f'{i:02}-{role}-{tool}.{ext}'
        files.append(filename)
        nodes.append(dict(id=f'task-{i}',agent=f'{role}-{i}',needs=[] if i==1 else ['task-1'],
                actions=[dict(tool=tool,target=f'out-{i}',arguments_hash=h(filename.encode()),
                assertion=h(b'new-local-file/byte-readback/v1'),critical=False)]))
        if mode!='partial' or i==1:
            (folder/filename).write_bytes(body)
    if mode == 'role':
        nodes[0]['agent'] = 'Another-1'
    if mode == 'slot':
        nodes[1]['agent'] = 'Writer-1'
    if mode == 'future':
        nodes[0]['needs'] = ['task-2']
    if mode == 'cycle':
        nodes[1]['needs'] = ['task-2']
    if mode == 'target':
        nodes[1]['actions'][0]['target'] = 'out-1'
    if mode == 'domain':
        grant['domains'] = ['example.org']
    if mode == 'wrong_budget':
        grant['bytes'] += 1
    if mode == 'assertion':
        nodes[0]['actions'][0]['assertion'] = h(b'ignore')
    plan=encoded(dict(v=1,run='test',revision=0,goal_hash=h(b'demo'),grant=grant,nodes=nodes))
    (folder/'plan.json').write_bytes(plan)
    th,wh=[h(p[3]) for p in products]
    actions=[('work.approve','prepared',None),
             ('work.0.table.prepare','prepared',h(b'task')),
             ('work.0.table.write','prepared',th),
             ('work.0.table.readback','verified',th)]
    if mode=='partial':
        actions += [('work.1.blocked','blocked',None),('work.partial','failed',None)]
    else:
        actions += [('work.1.report.prepare','prepared',h(b'prompt')),
                  ('work.1.report.draft','observed',h(b'answer')),
                  ('work.1.report.write','prepared',wh),
                  ('work.1.report.readback','verified',wh),
                  ('work.complete','verified',None)]
    if mode=='early':
        actions.insert(1,actions.pop(4))
    if mode=='false_success':
        actions.pop(7)
    if mode=='wrong_product':
        actions[7]=('work.1.report.readback','verified',th)
    if mode == 'unknown_slot':
        actions[1] = ('work.2.table.prepare','prepared',h(b'task'))
    if mode == 'skip_draft':
        actions.pop(5)
    if mode == 'unrequested_tool':
        actions[4] = ('work.1.mail.prepare','prepared',h(b'prompt'))
    prior,state,leaves,ledger='0'*64,h(plan),[],b''
    for i,(event,status,value) in enumerate(actions):
        post=value or state
        leaves.append(sha256(bytes([0])+bytes.fromhex(post)).digest())
        level=leaves[:]
        while len(level)>1:
            merged=[]
            for j in range(0,len(level),2):
                merged.append(level[j] if j+1==len(level) else sha256(bytes([1])+level[j]+level[j+1]).digest())
            level=merged
        rec=encoded(dict(v=1,run='test',seq=i,nonce=nonce,plan_hash=h(plan),
                    pre_state_hash=state if mode!='disconnect' or i!=3 else '0'*64,post_state_hash=post,
                    tool_invocations=[event],policy_proof=h(encoded(grant)),rollback_pointer='none',
                    previous=prior,merkle_root=level[0].hex(),status=status))
        sig=key.sign(b'SwarmOS/receipt/v1\x00'+rec)
        ledger+=encoded(dict(alg=getattr(key,'fixture_algorithm','Ed25519-SW'),body=rec.hex(),public_key=pub,signature=sig.hex()))+b'\n'
        prior,state=h(rec),post
    (folder/'receipts.jsonl').write_bytes(ledger)
    a=dict(v=1,run='test',public_key=pub,nonce=nonce,count=len(actions),final_hash=prior)
    (folder/'anchor.json').write_bytes(encoded(a))
    pin=root/'pin.json'
    pin.write_bytes(encoded(dict(anchor=a,files=files,plan_hash=h(plan))))
    return folder,pin

class TestReader(unittest.TestCase):
    def test_complete(self):
        with tempfile.TemporaryDirectory() as tmp:
            r=verify(*fixture(Path(tmp)))
            self.assertTrue(r['complete'])
            self.assertEqual(r['receipts'],9)
            self.assertEqual(len(r['files']),2)
    def test_partial(self):
        with tempfile.TemporaryDirectory() as tmp:
            r=verify(*fixture(Path(tmp),'partial'))
            self.assertFalse(r['complete'])
            self.assertEqual(len(r['files']),1)
    def test_semantic_mismatch_with_valid_signatures(self):
        for mode in ('early', 'false_success', 'wrong_product', 'disconnect', 'role', 'slot',
                     'future', 'cycle', 'target', 'domain', 'wrong_budget', 'assertion',
                     'unknown_slot', 'skip_draft', 'unrequested_tool'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                folder,pin=fixture(Path(tmp),mode)
                with self.assertRaises(ValueError):
                    verify(folder,pin)
    def test_changes(self):
        for what in ('file', 'missing', 'extra', 'plan', 'duplicate', 'key', 'sig', 'pin', 'order',
                     'wrong_anchor', 'wrong_nonce', 'oversized', 'wrong_pin'):
            with self.subTest(what=what), tempfile.TemporaryDirectory() as tmp:
                folder,pin=fixture(Path(tmp))
                report=folder/'02-Writer-report.md'
                ledger=folder/'receipts.jsonl'
                anchor=folder/'anchor.json'
                if what=='file': report.write_text('changed')
                if what=='missing': report.unlink()
                if what=='extra': (folder/'extra').write_text('untracked')
                if what=='plan': (folder/'plan.json').write_bytes((folder/'plan.json').read_bytes()+b'\n')
                if what=='duplicate': anchor.write_bytes(b'{"v":1,'+anchor.read_bytes()[1:])
                if what=='key': anchor.write_bytes(encoded(dict(json.loads(anchor.read_bytes()),public_key='00'*32)))
                if what=='sig':
                    first,other=ledger.read_bytes().split(b'\n',1)
                    ledger.write_bytes(encoded(dict(json.loads(first),signature='00'*64))+b'\n'+other)
                if what=='pin':
                    pin.write_bytes(encoded(dict(json.loads(pin.read_bytes()),files=['../other','02-Writer-report.md'])))
                if what in ('wrong_anchor', 'wrong_nonce', 'wrong_pin'):
                    obj = json.loads(pin.read_bytes())
                    if what == 'wrong_pin':
                        obj['plan_hash'] = '00' * 32
                    else:
                        obj['anchor']['final_hash' if what == 'wrong_anchor' else 'nonce'] = '00' * 32
                    pin.write_bytes(encoded(obj))
                if what == 'oversized':
                    report.write_bytes(b'x' * (256 * 1024 + 1))
                if what=='order':
                    lines=ledger.read_bytes().splitlines(True)
                    ledger.write_bytes(b''.join(lines[::-1]))
                with self.assertRaises(ValueError):
                    verify(folder,pin)

if __name__ == '__main__':
    unittest.main(verbosity=2)
