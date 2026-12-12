# SPDX-License-Identifier: MIT
"""Protocol-only negative tests. No socket, WSL, process or model is opened."""
from pathlib import Path
import runpy,unittest,json,copy,re,contextlib,io
base=Path(__file__).resolve().parent
backend=runpy.run_path(str(base/'bridge.py'))
receive=backend['receive']
src=(base/'trial.py').read_text(encoding='utf-8')
rust=(base.parent.parent/'desktop/src/chat.rs').read_text(encoding='utf-8')
system=re.search(r'role,\s*"(Answer the request accurately [^"]+)",\s*&extra,\s*384',rust)[1]
suffix=re.search(r'format!\("\{system\}( Only produce text[^"]+)"',rust)[1]
expected=dict(model='Qwen2.5-0.5B-Instruct-Q4_K_M',max_tokens=384,temperature=0.3,seed=72+sum(b'Assistant')%100,stream=False,enable_tools=False,messages=[dict(role='system',content=system+suffix),dict(role='user',content='What is 2 plus 3? Reply with one digit only.')])
def request(body=b'',method=b'POST /v1/chat/completions',key=b'not-a-credential',extra=b''):
    return (method+b' HTTP/1.1\r\nHost: 127.0.0.1:12134\r\nAuthorization: Bearer '+key+b'\r\n'+extra+
            b'Content-type: application/json\r\nContent-length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
def run(raw,number=2):
    class Reader:
        def __init__(self):self.raw=raw
        def recv(self,n):
            n=min(n,37)
            v,self.raw=self.raw[:n],self.raw[n:]
            return v
    with contextlib.redirect_stderr(io.StringIO()):
        return receive(Reader(),12134,'not-a-credential',number,expected)
class Tests(unittest.TestCase):
    def test_control(self):
        for n in [0,1]:self.assertEqual(run(request(method=b'GET /v1/models'),n),'LIST')
        self.assertEqual(run(request(json.dumps(expected).encode())),'ANSWER')
        # Read host literals without invoking its launch function.
        for m in expected['messages']:self.assertIn(m['content'],src)
        self.assertIn('seed='+str(expected['seed']),src)
        self.assertIn('enable_tools=False',src)
    def test_invalid(self):
        safe=json.dumps(expected).encode()
        for raw in [request(safe,key=b'spoof'),request(safe,method=b'POST /api/auth/login'),
                    request(safe,extra=b'Authorization: Bearer not-a-credential\r\n'),
                    request(safe,extra=b'Transfer-Encoding: chunked\r\n'),
                    request(safe,extra=b'Origin: http://example.invalid\r\n'),
                    request(safe.replace(b'{',b'{"stream":true,',1)),request(b'?'*4500),
                    request(safe).replace(b'127.0.0.1:12134',b'127.0.0.1:12135')]:
            with self.assertRaises(ValueError):run(raw)
        for field,value in [('max_tokens',385),('model','unreviewed'),('stream',0),('messages',[]),
                            ('seed',None),('enable_tools',True),('tools',[]),('mcp_enabled',True),
                            ('extra',0),('temperature',1.0)]:
            with self.assertRaises(ValueError):run(request(json.dumps({**expected,field:value}).encode()))
        for role in (0,1):
            changed=copy.deepcopy(expected)
            changed['messages'][role]['content']+=' more'
            with self.assertRaises(ValueError):run(request(json.dumps(changed).encode()))
if __name__=='__main__':unittest.main()
