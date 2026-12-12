# SPDX-License-Identifier: MIT
"""Check one offline two-seat recording against independent reviewer pins.

Use a trusted checkout with the same embedded runtime scripts and line endings.
Keep {anchor,source_anchor,slot,assets,part} outside the stationary folders.
Supply --source-folder to check the original signed run and selected bytes too.
Without that folder the source is a pinned commitment only. No browser, model,
network, shell, arbitrary file links or page content is executed by this check.
"""
import argparse
import json
from pathlib import Path
import re
import struct
import sys
import zlib

if __package__:
    from . import check_research as fmt
else:
    import check_research as fmt

work = fmt.work
require, binary, integer = fmt.require, fmt.binary, fmt.integer
load, digest, encode = fmt.load, fmt.digest, fmt.encode
ROOT = Path(__file__).resolve().parents[2] / "desktop"
VIEWS = [[1100,720],[390,780]]
LIMITS = ["NoNewPrivileges=yes","MemoryMax=896M","MemorySwapMax=0","CPUQuota=100%",
          "TasksMax=384","RuntimeMaxSec=25","TimeoutStopSec=2","KillMode=control-group",
          "PrivateNetwork=yes","PrivateTmp=yes"]
STAGES = ("loaded","interaction","checked")
STUDIO = "studio.local.v1/create-new-only/no-send/no-print/no-eval"
ASSETS = ("index.html","style.css","app.js")
ANCHOR_KEYS = "v run nonce public_key final_hash count"
PROTOCOL = "swarmos.browser.v1"


def policy_bytes():
    guest = ROOT/"guest"/"browser_seats"
    studio = ROOT/"studio"
    worker = (guest/"worker.py").read_bytes().decode()
    for name,file in zip(("STUDIO_INDEX","STUDIO_CSS","STUDIO_JS"), ASSETS):
        raw = (studio/file).read_bytes()
        if name == "STUDIO_JS":
            raw = raw.replace(b"\r\n",b"\n")
        worker = worker.replace(name,digest(raw))
    launch = (guest/"controller.py").read_bytes().decode()
    display = (guest/"x11.txt").read_bytes().decode()
    launch = launch.replace("XPOLICY",encode(display).decode()).replace("BROWSER_CODE",encode(worker).decode())
    return encode([PROTOCOL,"SwarmOS-L2","swarm","159.0.8154.58",LIMITS,digest(launch.encode()),VIEWS])


def canonical(raw):
    obj = fmt.parse(b'{"value":'+raw+b'}')["value"]
    require(encode(obj)==raw,"inconsistent JSON encoding")
    return obj


def png(raw,view):
    """Bounded CRC, raster size and scanline checks. No rendering or OCR."""
    require(raw.startswith(b"\x89PNG\r\n\x1a\n"),"invalid screenshot")
    pos = 8
    payload = bytearray()
    stride = 0
    finished = False
    metadata = {b"sRGB": 1, b"gAMA": 4, b"cHRM": 32, b"pHYs": 9}
    while pos < len(raw):
        require(not finished and pos+12<=len(raw),"invalid PNG framing")
        length, tag = struct.unpack_from(">I4s",raw,pos)
        end = pos+8+length
        require(end+4<=len(raw) and zlib.crc32(raw[pos+4:end])==struct.unpack_from(">I",raw,end)[0],
                "invalid PNG chunk")
        data = raw[pos+8:end]
        if pos == 8:
            require(tag==b"IHDR" and len(data)==13,"missing screenshot header")
            w,h,depth,mode,c,f,i = struct.unpack(">IIBBBBB",data)
            require([w,h]==view and depth==8 and mode in (2,6) and (c,f,i)==(0,0,0),"wrong browser viewport")
            stride = 1+w*(3 if mode==2 else 4)
        elif tag==b"IDAT":
            payload.extend(data)
        elif tag==b"IEND":
            require(length==0,"invalid PNG end")
            finished = True
        else:
            require(not payload and metadata.pop(tag, None) == length, "unexpected PNG chunk")
            if tag == b"sRGB":
                require(data[0] <= 3, "unsupported rendering intent")
            elif tag == b"pHYs":
                require(data[8] <= 1, "unsupported pixel units")
        pos = end+4
    require(finished and payload and stride,"incomplete screenshot")
    expected = stride*view[1]
    reader = zlib.decompressobj()
    pixels = reader.decompress(payload,expected+1)
    require(reader.eof and not reader.unused_data and not reader.unconsumed_tail
            and len(pixels)==expected and max(pixels[::stride])<=4,"invalid screenshot raster")


def layout(part,w,d):
    x,y=part
    return max(((w-7)//(x+3))*((d-7)//(y+3)), ((w-7)//(y+3))*((d-7)//(x+3)))


def findings(phase,slot,part):
    fmt.fields(phase,"stage begin_ns end_ns overflow baseline changed document_hash assets")
    start,end,overflow = (phase[k] for k in ("begin_ns","end_ns","overflow"))
    integer(start,1,2**64-1)
    integer(end,start+1,2**64-1)
    integer(overflow,0,100000)
    integer(phase["assets"],1,3)
    checks,issues = ["Heading visible"],[]
    if overflow:
        issues.append(f"Content extends {overflow} px past the viewport.")
    else:
        checks.append("Fits the viewport width")
    if part is None:
        require(phase["assets"]==1 and phase["baseline"] is None and phase["changed"] is None,
                "unexpected dynamic content")
        checks += ["Checked the end of the page" if slot==0 else "Checked the start of the page",
                   "Static page with no active controls"]
    else:
        require(phase["assets"]==3,"wrong project asset count")
        original=layout(part,256,256)
        field,w,d = ("width to 300 mm",300,256) if slot==0 else ("depth to 220 mm",256,220)
        changed=layout(part,w,d)
        integer(phase["baseline"],original,original)
        integer(phase["changed"],changed,changed)
        checks += [f"Set {field}. The calculated count went from {original} to {changed}.",
                   "Loaded the three signed project assets"]
    return checks,issues


def source_check(folder,pin,schemas,algorithm):
    anchor=pin["source_anchor"]
    require(load(folder/"anchor.json",4096)==encode(anchor),"source anchor mismatch")
    raw = load(folder/"plan.json",256*1024)
    plan = canonical(raw)
    slot = pin["slot"]
    if slot is None:
        policy = digest(STUDIO.encode())
        require(type(plan) is list and len(plan)==6 and plan[0]=="swarmos.studio.v1"
                and plan[1]==anchor["run"] and plan[3]==STUDIO,"wrong Studio plan")
        paths = ["Organizer.3mf","Handoff.eml","code/app.js","code/index.html","code/style.css","code/app.test.cjs"]
        require(plan[4]==paths and len(plan[5])==6,"wrong project files")
        folder_code = fmt.directory(folder/"code")
        fmt.inventory(folder_code, set(ASSETS)|{"app.test.cjs"})
        data = [load(folder_code/name,128*1024) for name in ASSETS]
        for i,name in enumerate(ASSETS[:2]):
            require(data[i]==(ROOT/"studio"/name).read_bytes(),"foreign project template")
        prefix,script = data[2].split(b"\n",1)
        require(script==(ROOT/"studio"/"app.js").read_bytes().replace(b"\r\n",b"\n")
                and prefix.startswith(b"const tray = Object.freeze(") and prefix.endswith(b")"),
                "foreign project code")
        # The prefix is data. Read ordinary JSON only, without executing JS.
        def number(s):
            require(re.fullmatch(r"[0-9]{1,3}(?:\.[0-9]{1,16})?",s),"invalid radius")
            return float(s)
        obj=json.loads(prefix[len(b"const tray = Object.freeze("):-1].decode(),
                       object_pairs_hook=work.unique,parse_float=number,parse_constant=work.invalid_number)
        fmt.fields(obj,"width depth height radius title")
        require([obj["width"],obj["depth"]]==pin["part"],"different project dimensions")
        integer(obj["width"],20,300)
        integer(obj["depth"],20,300)
        integer(obj["height"],4,180)
        fmt.text(obj["title"],72)
        require(type(obj["radius"]) in (int,float) and 0<obj["radius"]<=150,"invalid project geometry")
        expected={"studio.code.code/"+name:pin["assets"][i] for i,name in enumerate(ASSETS)}
        require([plan[5][i] for i in (3,4,2)]==pin["assets"],"project asset commitments differ")
        finish="studio.complete"
    else:
        require(schemas["plan"].is_valid(plan) and plan["run"]==anchor["run"],"wrong Work plan")
        policy=digest(encode(plan["grant"]))
        node=plan["nodes"][slot]
        role=re.fullmatch(r"([a-zA-Z]{1,24})-"+str(slot+1),node["agent"])
        require(role and len(node["actions"])==1 and node["actions"][0]["tool"]=="page",
                "source slot is not a page")
        filename=f"{slot+1:02}-{role[1]}-page.html"
        data=[load(folder/filename,256*1024)]
        expected={f"work.{slot}.page.readback":pin["assets"][0]}
        finish="work.complete"
    require(list(map(digest,data))==pin["assets"],"source bytes differ")
    start=digest(raw)
    steps=fmt.ledger(load(folder/"receipts.jsonl",1024*1024),anchor,start,policy,schemas,algorithm=algorithm)
    previous=start
    for _,status,before,after in steps:
        require(status in ("prepared","verified","observed") and before==previous,
                "disconnected or failed source event")
        previous=after
    if slot is None:
        require(steps[:3]==[("studio."+name+".prepare","prepared",start,start)
                           for name in ("geometry","draft","code")],"wrong Studio approval")
    else:
        require(steps[0]==("work.approve","prepared",start,start),"wrong Work approval")
        prefix=f"work.{slot}."
        selected=[(op[len(prefix):],status,after) for op,status,_,after in steps if op.startswith(prefix)]
        require([(op,status) for op,status,_ in selected]==[
                ("page.prepare","prepared"),("page.draft","observed"),
                ("page.write","prepared"),("page.readback","verified")]
                and selected[-2][2]==pin["assets"][0],"wrong Work page sequence")
    require(steps[-1][:2]==(finish,"verified") and steps[-1][2]==steps[-1][3],"incomplete source")
    for name,wanted in expected.items():
        require([(status,after) for op,status,_,after in steps if op==name]==[("verified",wanted)],
                "missing source readback")


def _verify(folder,pin_path,source_folder,algorithm):
    folder=fmt.directory(folder)
    if source_folder is not None:
        origin=fmt.directory(source_folder)
        require(not folder.is_relative_to(origin) and not origin.is_relative_to(folder)
                and not Path(pin_path).absolute().is_relative_to(origin),"source and pin must be separate")
    pin=fmt.external(pin_path,folder)
    fmt.fields(pin,"anchor source_anchor slot assets part")
    schemas=work.validators()
    a,source=pin["anchor"],pin["source_anchor"]
    fmt.anchor(a,8,schemas,algorithm=algorithm)
    integer(source["count"],1,1024)
    fmt.anchor(source,source["count"],schemas,algorithm=algorithm)
    require(a["public_key"]==source["public_key"] and all(a[k]!=source[k] for k in ("run","nonce","final_hash")),
            "unrelated signing identity or reused run")
    a={k:a[k] for k in ANCHOR_KEYS.split()}
    source=pin["source_anchor"]={k:source[k] for k in ANCHOR_KEYS.split()}
    slot,assets,part=pin["slot"],pin["assets"],pin["part"]
    require(type(assets) is list,"invalid asset pins")
    if slot is None:
        require(type(part) is list and len(part)==2 and len(assets)==3,"missing project pins")
        for side in part:
            integer(side,20,300)
    else:
        integer(slot,0,5)
        require(part is None and len(assets)==1,"unexpected page assets")
    for asset in assets:
        binary(asset,32)
    if source_folder is not None:
        source_check(origin,pin,schemas,algorithm)
    policy=digest(policy_bytes())
    manifest=encode([PROTOCOL,source,slot,part,assets,VIEWS,policy])
    fmt.inventory(folder,{"anchor.json","plan.json","summary.json","receipts.jsonl"} |
                  {f"{i}-{s}.{ext}" for i in (0,1) for s in STAGES for ext in ("json","png")})
    require(load(folder/"anchor.json",4096)==encode(a) and load(folder/"plan.json",16384)==manifest,
            "browser plan or anchor differs from the independent pin")
    plan=digest(manifest)
    rows=fmt.ledger(load(folder/"receipts.jsonl",65536),a,plan,policy,schemas,algorithm=algorithm)
    require(rows[0]==("browser.approve","prepared",source["final_hash"],plan),"wrong source handoff")
    phases,times,titles,windows,details=[0,0],[0,0],[None,None],[None,None],[None,None]
    previous=plan
    for op,status,pre,post in rows[1:-1]:
        m=re.fullmatch(r"browser\.([01])\.(loaded|interaction|checked)",op)
        require(m and pre==previous and status=="observed","wrong browser event or predecessor")
        i,stage=int(m[1]),m[2]
        require(phases[i]<3 and STAGES[phases[i]]==stage and (stage=="loaded" or min(phases)>0),
                "unexpected seat sequence")
        name=f"{i}-{stage}"
        raw=load(folder/(name+".json"),8192)
        require(digest(raw)==post,"observation changed")
        v,who,view,us,frame,phase=canonical(raw)
        integer(v,1,1)
        integer(who,i,i)
        integer(us,max(1,times[i]),20_000_000)
        times[i]=us
        require(encode(view)==encode(VIEWS[i]) and phase["stage"]==stage,"wrong viewpoint")
        image=load(folder/(name+".png"),1024*1024)
        require(digest(image)==frame,"screenshot changed")
        png(image,view)
        if stage=="loaded":
            fmt.fields(phase,"stage title")
            fmt.text(phase["title"],240)
            titles[i]=phase["title"]
        elif stage=="interaction":
            fmt.fields(phase,"stage x y")
            integer(phase["x"],0,view[0]-1)
            integer(phase["y"],0,view[1]-1)
        else:
            checks,issues=findings(phase,i,part)
            lo,hi=phase["begin_ns"],phase["end_ns"]
            require((hi-lo)//1000<=us and phase["document_hash"]==assets[0],"wrong time or document")
            windows[i]=(lo,hi)
            details[i]=[frame,checks,issues]
        phases[i]+=1
        previous=post
    require(phases==[3,3] and titles[0]==titles[1],"inconsistent document titles")
    overlap=max(0,min(w[1] for w in windows)-max(w[0] for w in windows))//1_000_000
    summary=encode([1,a["run"],source["run"],assets[0],overlap,details])
    require(summary==load(folder/"summary.json",16384) and
            rows[-1]==("browser.finish","verified",previous,digest(summary)),"wrong final summary")
    return dict(complete=True,algorithm=algorithm,receipts=8,screenshots=6,
                source_bytes_checked=source_folder is not None,source_chain_checked=source_folder is not None,
                measured_overlap_ms=overlap,overflow_issues=sum(len(row[2]) for row in details),
                hardware_attested=False,clock_independently_verified=False,execution_replayed=False)


def verify(folder,pin_path,*,source_folder=None,algorithm=work.SOFTWARE):
    try:
        return _verify(folder,pin_path,source_folder,algorithm)
    except (OSError,ValueError,KeyError,TypeError,IndexError,RecursionError,OverflowError,struct.error,zlib.error):
        raise work.Rejected("malformed browser proof") from None


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder")
    cli.add_argument("pin")
    cli.add_argument("--source-folder")
    work.algorithm_arg(cli)
    args=cli.parse_args()
    try:
        result=verify(args.folder,args.pin,source_folder=args.source_folder,algorithm=args.algorithm)
    except work.Rejected:
        sys.exit("Browser evidence rejected. Check reviewed pins, source and receipt files.")
    print(json.dumps(result,indent=2))


if __name__=="__main__":
    main()
