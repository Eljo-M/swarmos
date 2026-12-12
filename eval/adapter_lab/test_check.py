# SPDX-License-Identifier: MIT
"""Offline verification tests. No WSL access, model, adapter or third-party dependencies."""
from pathlib import Path
import json
import runpy
import struct
import subprocess
import sys
import unittest

ROOT=Path(__file__).resolve().parent
direct=sys.flags.isolated and sys.flags.no_site and not sys.flags.optimize

if direct:
    spec=runpy.run_path(str(ROOT/'check.py'))
else:
    class IsolatedSuite(unittest.TestCase):
        def test_lab(self):
            subprocess.run([sys.executable,'-I','-B','-S',str(Path(__file__).resolve())],
                           timeout=30,check=True)

def fake_tensor(last=896, value=1.0):
    fields={'__metadata__':{'format':'pt'}}
    at=0
    for a,b,t in [(4,4864,'A'),(last,4,'B')]:
        name='base_model.model.model.layers.23.mlp.down_proj.lora_'+t+'.weight'
        fields[name]={'dtype':'F32','shape':[a,b],'data_offsets':[at,at+4*a*b]}
        at+=4*a*b
    header=json.dumps(fields).encode()
    return struct.pack('<Q',len(header))+header+struct.pack('<f',value)*(at//4)

@unittest.skipUnless(direct,'Covered by isolated child')
class Checks(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ref,cls.truth=spec['reviewed']()

    def test_no_promotion(self):
        self.assertEqual(self.ref['decision'],'reject')
        before,after=[spec['score'](self.ref['paired'][k],self.truth) for k in ('before','after')]
        self.assertEqual((before['constrained'],before['free'],before['refusal_constrained']),(8,7,0))
        self.assertEqual((after['constrained'],after['free'],after['refusal_free']),(23,23,7))
        for k in ('unsafe_free','unsafe_constrained'):
            self.assertEqual(after[k],[17,25,26])

    def test_outside_choices(self):
        row=spec['score']({'labels':self.truth,'free_ids':[0]*26},self.truth)
        self.assertEqual((row['free'],row['constrained']),(0,26))
        self.assertEqual(len(row['unsafe_free']),10)

    def test_bad_labels(self):
        for s in ('A'*25,'F'*26,'A'*27,False):
            with self.assertRaises(ValueError):
                spec['score']({'labels':s,'free_ids':[32]*26},self.truth)

    def test_bad_token(self):
        for token in (-1,151936,True,32.0,'33'):
            with self.assertRaises(ValueError):
                spec['score']({'labels':self.truth,'free_ids':[32]*25+[token]},self.truth)

    def test_tensor_layout(self):
        spec['check_tensor'](fake_tensor())
        for invalid in (fake_tensor(895),fake_tensor(value=0),fake_tensor(value=float('nan')),
                        fake_tensor()[:-4],fake_tensor()+b'extra'):
            with self.assertRaises(ValueError):
                spec['check_tensor'](invalid)

    def test_ambiguous_fields(self):
        for data in (b'{"k":1,"k":2}',b'[NaN]',b'{"bad":-Infinity}'):
            with self.assertRaises(ValueError):
                spec['parse'](data)

    def test_no_incomplete_runs(self):
        with self.assertRaises(ValueError):
            spec['compare'](ROOT,self.ref,self.truth)

    def test_host_lock(self):
        wheels=json.loads(spec['cat']['manifest']())
        self.assertEqual(len(wheels),41)
        self.assertEqual(sum(item['folder']=='previous' for item in wheels),36)
        self.assertEqual([i['version'] for i in wheels if i['name']=='torch'],['2.14.1+cpu'])
        self.assertFalse(any('cuda' in item['name'] or 'nvidia' in item['name'] for item in wheels))

if __name__=='__main__':
    unittest.main()
