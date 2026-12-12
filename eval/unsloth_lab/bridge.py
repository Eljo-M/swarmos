# SPDX-License-Identifier: MIT
"""One-shot local test only. Never proxy arbitrary input, URL, header, token or model."""
import os,sys,socket,ctypes,msvcrt,threading,time,json,secrets,hashlib,hmac,re
def need(ok):
    if not ok: raise ValueError('QA protocol rejected')
def require_pipes():
    for fd in (0,1):
        handle=ctypes.c_void_p(msvcrt.get_osfhandle(fd))
        need(ctypes.windll.kernel32.GetFileType(handle)==3 and not os.isatty(fd))
def unique(pairs):
    obj=dict(pairs);need(len(obj)==len(pairs));return obj
def canonical(v):return json.dumps(v,sort_keys=True,separators=(',',':'),allow_nan=False).encode()
def receive(sock,port,token,step,exact):
    expected=b'GET /v1/models HTTP/1.1' if step<2 else b'POST /v1/chat/completions HTTP/1.1'
    deadline=time.monotonic()+3
    data=b''
    while b'\r\n\r\n' not in data:
        chunk=sock.recv(8192)
        need(chunk and time.monotonic()<deadline)
        data+=chunk;need(len(data)<=12288)
    head,body=data.split(b'\r\n\r\n',1)
    lines=head.split(b'\r\n');need(lines[0]==expected and len(head)<=8192)
    headers={}
    for line in lines[1:]:
        k,_,v=line.partition(b':')
        k=k.lower()
        need(k in [b'host',b'authorization',b'accept',b'content-type',b'content-length',b'connection',b'user-agent',b'accept-encoding'] and k not in headers and len(v)<=512)
        headers[k]=v.strip()
    need(headers[b'host']==f'127.0.0.1:{port}'.encode())
    need(hmac.compare_digest(headers[b'authorization'],b'Bearer '+token.encode()))
    size=headers.get(b'content-length',b'0')
    need(re.fullmatch(rb'[0-9]{1,4}',size))
    n=int(size);need(n<=4096 and len(body)<=n)
    if step<2:need(n==0);return 'LIST'
    need(headers[b'content-type']==b'application/json' and n>0)
    while len(body)<n:
        chunk=sock.recv(n-len(body))
        need(chunk and time.monotonic()<deadline)
        body+=chunk
    actual=json.loads(body.decode(),object_pairs_hook=unique)
    need(canonical(actual)==canonical(exact))
    print('Scoped request SHA-256',hashlib.sha256(body).hexdigest(),file=sys.stderr,flush=True)
    return 'ANSWER'
def serve(p,exact):
    require_pipes()
    cancel=threading.Event()
    def owner():
        try:os.read(0,1)
        finally:cancel.set()
    threading.Thread(target=owner,daemon=True).start()
    token='sk-unsloth-qa-'+secrets.token_hex(32)
    with socket.socket() as service:
        service.setsockopt(socket.SOL_SOCKET,socket.SO_EXCLUSIVEADDRUSE,1)
        service.bind(('127.0.0.1',0));service.listen(2)
        service.settimeout(.3)
        port=service.getsockname()[1]
        print(json.dumps(dict(port=port,token=token)),flush=True)
        deadline=time.monotonic()+90
        for step in range(3):
            while True:
                if cancel.is_set():return
                need(time.monotonic()<deadline and p.poll() is None)
                try:s,addr=service.accept(); break
                except socket.timeout:pass
            with s:
                try:
                    need(addr[0]=='127.0.0.1')
                    s.settimeout(3)
                    op=receive(s,port,token,step,exact)
                    need(not cancel.is_set())
                    p.stdin.write(op.encode()+b'\n');p.stdin.flush()
                    result=json.loads(p.stdout.readline(524290),object_pairs_hook=unique)
                    need(set(result)=={'status','value'} and result['status']=='wire')
                    body=canonical(result['value'])
                    need(0<len(body)<=524288 and not cancel.is_set())
                except Exception:
                    s.sendall(b'HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n')
                    raise
                s.sendall(b'HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: '+str(len(body)).encode()+b'\r\n\r\n'+body)
                print('QA validated response',step+1,len(body),hashlib.sha256(body).hexdigest(),file=sys.stderr,flush=True)
