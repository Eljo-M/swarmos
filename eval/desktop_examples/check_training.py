# SPDX-License-Identifier: MIT
"""Verify an offline planner SFT export with an independently captured pin.

Supply zero source folders (commitments only) or all source Work folders.
Only explicitly provided local paths are opened. No original source text,
model, credentials, browser, network or tokenizer is needed.
"""
import argparse
import json
from pathlib import Path
import re
import sys

if __package__:
    from . import check_research as fmt
else:
    import check_research as fmt

work = fmt.work
require, encode, digest, parse = fmt.require, fmt.encode, fmt.digest, fmt.parse
fields, integer, load, binary = fmt.fields, fmt.integer, fmt.load, fmt.binary
PROFILE = b"swarmos.training.local.v1/reviewed-planner-projection/no-original-text/no-network/no-training"
POLICY = digest(PROFILE)
RECIPIENT = "local operator only"
PURPOSE = "offline planner SFT review and separate holdout"
TEMPLATES = {
    "inspect": ("Analyst", "Inspect the selected text file"),
    "edit": ("Editor", "Apply the approved replacement to a new copy"),
    "table": ("Analyst", "Export the reviewed column totals"),
    "report": ("Writer", "Summary report"),
    "page": ("Designer", "Public information page"),
    "checklist": ("Organizer", "Action checklist"),
    "mail": ("Writer", "Unsent email draft")
}
DOCS = {"report", "page", "checklist", "mail"}
SUFFIX = {"inspect": "txt", "table": "tsv", "report": "md", "checklist": "md", "mail": "eml", "page": "html"}
EDIT = set("rs go ts tsx jsx cpp c h cs json toml css md txt yaml yml java kt swift sql".split())
SECRET = re.compile(r"\b(?:passwords?|passwd|passphrase|credentials?|bearer|secrets?|auth|authorization|"
                    r"tokens?|cookie|ssh|oauth|localhost|private ?key|api ?key|https?|ftp|www|account|iban|ssn|uuid|"
                    r"pin|username|phone|mobile|dob)\b|(?:^| )sk[-_]|ignore (?:prior|previous)|system prompt",re.I)


def public(s, limit):
    fmt.text(s, limit)
    require(len(s)>=3 and s.strip()==s and "  " not in s and not SECRET.search(s)
            and not re.search(r"\.(?=\S)",s) and any(x.isalpha() for x in s)
            and all((x.isalpha() and x not in "\u115f\u1160\u3164\uffa0") or x in "0123456789 ,.'’-!?()" for x in s)
            and sum(x.isdigit() for x in s)<=8,"unsafe description")
    for word in re.findall(r"\w+",s):
        digits=sum(x.isdigit() for x in word)
        require(len(word)<=32 and digits<4 and not (digits and len(word)>7)
                and not re.fullmatch(r"[a-fA-F0-9]{12,}",word),"unsafe word")


def normalized(s):
    return "".join(c for c in s.lower() if c.isalnum())


def example(line, binding):
    require(len(line)<=8192 and line.endswith(b"\n") and digest(line)==binding["row_hash"],"row changed")
    obj=parse(line)
    fields(obj,"messages")
    require(encode(obj)+b"\n"==line and type(obj["messages"]) is list and len(obj["messages"])==2,"invalid row")
    user,assistant=obj["messages"]
    for m,role in ((user,"user"),(assistant,"assistant")):
        fields(m,"role content")
        require(m["role"]==role,"incorrect message role")
    raw=assistant["content"]
    fmt.text(raw,8192)
    target=parse(raw.encode())
    fields(target,"jobs")
    jobs=target["jobs"]
    require(type(jobs) is list and 2<=len(jobs)<=6 and encode(target)==raw.encode(),"wrong job count or encoding")
    tools=[j["tool"] for j in jobs]
    editorial=all(t in DOCS for t in tools)
    require(binding["schema"]==("editorial" if editorial else "constrained"),"wrong sampler")
    expected,topology,seen=[],[],set()
    changed=False
    for i,(j,tool) in enumerate(zip(jobs,tools)):
        fields(j,"role tool headline uses" if editorial else "role tool task after")
        role,task=TEMPLATES[tool]
        require(role==j["role"] and (tool in DOCS or tools.count(tool)==1),"unsupported role or action")
        label=j["headline" if editorial else "task"]
        public(label,74 if editorial else 150)
        require((tool,label.lower()) not in seen,"duplicate task")
        seen.add((tool,label.lower()))
        if editorial:
            integer(j["uses"],0,i)
            after=j["uses"]-1 if j["uses"] else None
        else:
            after=j["after"]
            if after is not None:
                integer(after,0,i-1)
        topology.append((tool,after))
        if tools.count(tool)>1:
            task+=f" {tools[:i+1].count(tool)}"
        step=f"Step {i+1}. "
        if after is not None:
            step+=f"Wait for step {after+1}. "
        if tool in DOCS:
            step+="Prepare this draft - "
        expected.append(step+task+".")
        changed |= task!=label
    prompt=user["content"]
    if prompt!=" ".join(expected):
        public(prompt,640)
        changed=True
    require(changed is binding["edited"],"incorrect edit label")
    require(digest(encode(sorted(set(tools))))==binding["family_hash"],"wrong workflow family")
    return normalized(prompt),normalized(raw),topology


def source_verify(folder,binding,topology,key,schemas,algorithm):
    raw=load(folder/"anchor.json",4096)
    a=parse(raw)
    fmt.anchor(a,a["count"],schemas,algorithm=algorithm)
    require(a["public_key"]==key and digest(raw)==binding["source_anchor_hash"]
            and a["final_hash"]==binding["source_final_hash"],"wrong source")
    data=load(folder/"plan.json",262144)
    plan=parse(data)
    require(schemas["plan"].is_valid(plan) and plan["run"]==a["run"] and digest(data)==binding["source_plan_hash"],
            "wrong source plan")
    grant=plan["grant"]
    tools={tool for tool,_ in topology}
    require(grant["domains"]==grant["critical"]==[] and grant["cost_micros"]==0
            and grant["apps"]==(["configured-model"] if tools&DOCS else [])
            and sorted(tools)==grant["tools"] and grant["roots"]==["work-"+a["run"]]
            and len(plan["nodes"])==len(topology),"unsupported Work grant")
    rows=fmt.ledger(load(folder/"receipts.jsonl",1024*1024),a,digest(data),digest(encode(grant)),schemas,
                    algorithm=algorithm)
    require(rows[0]==("work.approve","prepared",digest(data),digest(data))
            and rows[-1][:2]==("work.complete","verified") and rows[-1][2]==rows[-1][3],"incomplete source")
    require(all(x[3]==y[2] for x,y in zip(rows,rows[1:])),"broken source state")
    names={"anchor.json","plan.json","receipts.jsonl"}
    visible={f.name for f in folder.iterdir()}
    count=2
    for i,(node,(tool,after)) in enumerate(zip(plan["nodes"],topology)):
        match=re.fullmatch(r"([A-Za-z]{1,24})-"+str(i+1),node["agent"])
        require(match and node["id"]==f"task-{i+1}" and len(node["actions"])==1
                and node["needs"]==([] if after is None else [f"task-{after+1}"]),"wrong dependency")
        action=node["actions"][0]
        require(action["tool"]==tool and action["target"]==f"out-{i+1}" and action["critical"] is False,
                "wrong source capability")
        prefix=f"{i+1:02}-{match[1]}-{tool}."
        candidates={prefix+ext for ext in (EDIT if tool=="edit" else [SUFFIX[tool]])}&visible
        require(len(candidates)==1,"source output missing or ambiguous")
        filename=candidates.pop()
        names.add(filename)
        h=digest(load(folder/filename,262144))
        p=f"work.{i}.{tool}."
        events=[(idx,op[len(p):],st,post) for idx,(op,st,_,post) in enumerate(rows) if op.startswith(p)]
        expected=[("prepare","prepared")]+([("draft","observed")] if tool in DOCS else [])
        expected += [("write","prepared"),("readback","verified")]
        require([(op,st) for _,op,st,_ in events]==expected and events[-1][3]==events[-2][3]==h,
                "source readback failed")
        if after is not None:
            require(any(r[0]==f"work.{after}.{topology[after][0]}.readback" for r in rows[:events[0][0]]),
                    "premature dependent lane")
        count+=len(events)
    require(len(rows)==count,"extra source operations")
    fmt.inventory(folder,names)


def _verify(folder,pin_path,sources,algorithm):
    root=fmt.directory(folder)
    checked=[]
    for path in sources:
        d=fmt.directory(path)
        require(not d.is_relative_to(root) and not root.is_relative_to(d)
                and not Path(pin_path).absolute().is_relative_to(d),"source and pin must be separate")
        checked.append(d)
        require(len(checked)<=32,"too many sources")
    pin=fmt.external(pin_path,root)
    fields(pin,"run folder hash holdout_hash train holdout anchor")
    a=pin["anchor"]
    schemas=work.validators()
    integer(pin["train"],1,32)
    integer(pin["holdout"],0,32-pin["train"])
    hold=bool(pin["holdout"])
    fmt.anchor(a,4 if hold else 3,schemas,algorithm=algorithm)
    require(pin["run"]==a["run"] and pin["folder"]=="training-"+a["run"],"wrong export run")
    require(load(root/"anchor.json",4096)==encode({k:a[k] for k in "v run nonce public_key final_hash count".split()}),
            "wrong anchor")
    fmt.inventory(root,{"anchor.json","manifest.json","receipts.jsonl","sft.jsonl"}|({"holdout.jsonl"} if hold else set()))
    raw=load(root/"manifest.json",65536)
    m=parse(raw)
    fields(m,"v run recipient purpose issued_utc_ms expires_utc_ms sft_sha256 holdout_sha256 sources")
    integer(m["v"],1,1)
    integer(m["issued_utc_ms"],1,2**64-1)
    integer(m["expires_utc_ms"],1,2**64-1)
    require(encode(m)==raw and m["run"]==a["run"] and m["recipient"]==RECIPIENT and m["purpose"]==PURPOSE
            and m["expires_utc_ms"]==m["issued_utc_ms"]+600000 and m["sft_sha256"]==pin["hash"]
            and m["holdout_sha256"]==pin["holdout_hash"],"manifest mismatch")
    files=[["sft.jsonl",pin["hash"]]]
    if hold:
        files.append(["holdout.jsonl",pin["holdout_hash"]])
    else:
        require(pin["holdout_hash"] is None,"unexpected holdout")
    bindings=m["sources"]
    require(type(bindings) is list and len(bindings)==pin["train"]+pin["holdout"],"invalid examples")
    plan=digest(raw)
    steps=fmt.ledger(load(root/"receipts.jsonl",65536),a,plan,POLICY,schemas,algorithm=algorithm)
    expected=[("training.approve","prepared",digest(encode(bindings)),plan)]
    data={}
    previous=plan
    for fn,h in files:
        split="train" if fn=="sft.jsonl" else "holdout"
        raw_rows=load(root/fn,32*8192)
        require(digest(raw_rows)==h and raw_rows.endswith(b"\n"),"dataset bytes changed")
        lines=raw_rows.splitlines(keepends=True)
        require(len(lines)==pin[split],"wrong number of rows")
        data[split]=iter(lines)
        expected.append((f"training.{fn[:-6]}.readback","verified",previous,h))
        previous=h
    expected.append(("training.finish","verified",previous,digest(encode(files))))
    require(steps==expected,"wrong signed state transition")
    roots={}
    if checked:
        require(len(checked)==len(bindings),"supply every original source folder or none")
        for d in checked:
            roots[digest(load(d/"anchor.json",4096))]=d
    ids,prompts,targets,families=set(),set(),set(),{}
    for b in bindings:
        fields(b,"source_anchor_hash source_plan_hash source_final_hash schema edited split family_hash row_hash")
        for k in ("source_anchor_hash","source_plan_hash","source_final_hash","family_hash","row_hash"):
            binary(b[k],32)
        key,split=b["source_anchor_hash"],b["split"]
        require(key not in ids and split in data and families.setdefault(b["family_hash"],split)==split,
                "source replay or family overlap")
        prompt,target,topology=example(next(data[split]),b)
        require(prompt not in prompts and target not in targets,"duplicate example")
        ids.add(key)
        prompts.add(prompt)
        targets.add(target)
        if checked:
            source_verify(roots[key],b,topology,a["public_key"],schemas,algorithm)
    return dict(algorithm=algorithm,train=pin["train"],holdout=pin["holdout"],edited=sum(b["edited"] for b in bindings),
                source_chains_checked=len(roots),hardware_attested=False,quality_measured=False,training_executed=False)


def verify(folder,pin_path,*,sources=(),algorithm=work.SOFTWARE):
    try:
        return _verify(folder,pin_path,sources,algorithm)
    except (OSError,ValueError,KeyError,TypeError,IndexError,RecursionError,OverflowError,StopIteration,AttributeError):
        raise work.Rejected("malformed training evidence") from None


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder")
    cli.add_argument("pin")
    cli.add_argument("--source",action="append",default=[],help="original sealed Work folder, repeat for each run")
    work.algorithm_arg(cli)
    args=cli.parse_args()
    try:
        result=verify(args.folder,args.pin,sources=args.source,algorithm=args.algorithm)
    except work.Rejected:
        sys.exit("Training proof rejected. Check the reviewed pin and recording integrity.")
    print(json.dumps(result,indent=2))


if __name__=="__main__":
    main()
