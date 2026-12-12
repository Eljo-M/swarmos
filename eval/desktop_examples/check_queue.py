# SPDX-License-Identifier: MIT
"""Read-only, offline verification of a SwarmOS queue and accepted results.

CLI: python check_queue.py WORKSPACE TRUSTED_PIN.json
Python: check_queue.verify(workspace, pin_path) returns a redacted summary or
raises Rejected on invalid or inaccessible evidence. CLI exits 0 for every current
task accepted, 2 for an intact partial plan, 1 for rejection. Never supply
an untrusted pin derived from the directories under review.
The whole queue uses the same externally selected signing profile and key.
Use --algorithm ES256-TPM-PCP or algorithm="ES256-TPM-PCP" for platform
receipts. The default Ed25519-SW rejects platform receipts. A signature
alone cannot establish hardware attestation.

Pin v1 API (JSON, UTF-8)
  {v:1, source:QUEUE_ANCHOR_OR_NULL, proposal?:{goal,model,workers,jobs},
   events:[{kind:"revision",anchor,jobs},
           {kind:"result",anchor,revision,source,slot},
           {kind:"accept",anchor,revision,slot,evidence}, ...]}
source may also be the full queue_plan response incl. anchor. Proposal jobs
are the original ordered {tool,subject,task,count,after} rows. Revision jobs
are the edited ordered {tool,subject,count,after} rows captured on review.
Use zero-based slot, after=null or one earlier slot, revision=current
revision anchor.run, evidence=full result anchor. Record every revision
and acceptance in order. The pin may contain sensitive text. Keep it private.
For commitment-only revisions, replace subject with job_hash and scope_hash
from projection(job,index). The caller must derive these from the reviewed
terms independently, before accepting. This weaker mode trusts those
associations and cannot check the subject, input spelling or content itself.

Use local stationary copies named queue-RUN, handoff-RUN and the native
prefix-RUN. Copy anchor.json and receipts.jsonl for each. Include
commitments.json in each handoff directory. No credentials, model calls
or HTTP services are required.

Optional --files-with-host SHA256 requests strict on-disk validation for every
accepted operation. Supply the trusted Windows helper digest separately. This
profile requires unredacted jobs and all saved outputs. Calculator, Notepad
and photo results are supported, as are research collections with locator
proofs and complete research exports. Other tools fail closed.

Every accepted research_export requires an unredacted research parent,
its locators.json, both research-RUN folders and all three exported files.
The tenet here is exact collection identity. Full reconstruction is mandatory
even without --files-with-host. It does not verify the truth of the research.

Linked Notepad revisions add input="calculator_result", an empty subject
and after pointing to an earlier Calculator row. Record the result event
between the source acceptance and destination acceptance, including a full
ticket anchor and the zero-based source and destination slots. Use
--links-with-host SHA256 for mixed plans or --files-with-host for a complete
on-disk check. The Calculator replay and destination plan, untouched empty
launch file and verified copy are mandatory for a completed transfer. Only
the signed expiry commitment is checked. Timing and popup consent cannot
be established from this history.

Current research revisions commit to the requested number of abstracts, from
one through sixty. Only use --legacy-research for older research revisions
where count was always the placeholder 1. Legacy receipts cannot prove that
the requested number and the reviewed number were the same.

The signed proof binds task order, dependencies, result anchors and operator
acceptance. Distinct sibling acceptances have no signed total order. Receipt
order cannot prove wall time, actual user presence or an absence of later
revisions. The operator's decision about task suitability is not a factual
check. Most source bodies omit raw operator inputs. The verifier relies on
the signed result-scope commitment for those and does not certify current
files, screen state, real-world side effects or hardware attestation.
"""
import argparse
import json
import os
from pathlib import Path
import re
import sys

if __package__:
    from . import check_research as fmt
else:
    import check_research as fmt

binary, digest, encode = fmt.binary, fmt.digest, fmt.encode
parse, require, integer, fields = fmt.parse, fmt.require, fmt.integer, fmt.fields
Rejected = fmt.work.Rejected
PLAN = digest(b"queue.v1/unaltered-clauses/no-history/no-action/review-required")
HANDOFF = digest(b"queue.handoff.v1/local/one-observation/explicit-acceptance/no-content-no-grant")
MANUAL = digest(b"queue.manual.v1")
PREFIX = dict(launch="launch", local="find", control="access", office="windows",
              files="work", approval="work", calculator="windows", notepad="windows",
              research="research", research_export="research", photos="photos")
LIMITS = dict(launch=52, control=52, office=5, files=240, approval=240, notepad=500,
              local=160, calculator=25, research=120, research_export=240, photos=88, unsupported=0)
SIMPLE = {
    "launch": ("launch.approve", "prepared", "launch.request", "observed",
               digest(b"launch.v1:AppsFolder+reviewed-GUI+signed+no-arguments+native-approval")),
    "local": ("local.find", "prepared", "local.find", "observed",
              digest(b"local-search/v1;fixed-local;picker-only;attributes;deny-links;read-only;no-network")),
}
BAD = "result scope or task order mismatch"


def scope(tool, subject, count, *, legacy_research=False):
    if tool == "research_export":
        # The scope is resolved only at acceptance, once the exact collection is known.
        return None
    if tool in ("control", "office", "launch"):
        subject = subject.strip().translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                                                         "abcdefghijklmnopqrstuvwxyz")).removeprefix("microsoft ")
    if tool == "calculator":
        subject = subject.replace(" ", "").replace("×", "*").replace("−", "-")
    version = 2 if tool == "research" and not legacy_research else 1
    return digest(f"queue.result.v{version}/{tool}/{count}/{subject}".encode())


def projection(job, index, *, legacy_research=False):
    """Build a redacted trusted pin row from the actual reviewed UI input."""
    fields(job, "tool subject count after"+(" input" if "input" in job else ""))
    tool, count, after = job["tool"], job["count"], job["after"]
    require(tool in LIMITS, BAD)
    if tool == "research_export":
        require(not legacy_research and after is not None and type(count) is int and count == 1, BAD)
    fmt.text(job["subject"], LIMITS[tool], optional=True)
    require("\u00ad" not in job["subject"], BAD)
    ordered = dict(tool=tool, subject=job["subject"], count=count, after=after)
    if "input" in job:
        require(job["input"] == "calculator_result" and tool == "notepad"
                and not job["subject"] and after is not None and count == 1, BAD)
        ordered["input"] = job["input"]
    domain = "queue.job.v2" if tool in ("research", "research_export") and not legacy_research else "queue.job.v1"
    result = dict(tool=tool, count=count, after=after,
                  job_hash=digest(encode([domain, index, ordered])),
                  scope_hash=scope(tool, job["subject"], count, legacy_research=legacy_research))
    if "input" in job:
        result["input"] = job["input"]
    return result


def shape(job, i):
    tool = job["tool"]
    require(tool in LIMITS, BAD)
    integer(job["count"], 1, {"photos":12, "research":60}.get(tool, 1))
    if job["after"] is not None:
        integer(job["after"], 0, i-1)


def proposal_commitment(p):
    fields(p, "goal model workers jobs")
    fmt.text(p["model"], 512)
    require(type(p["goal"]) is str and 1 <= len(p["goal"]) <= 2400, BAD)
    integer(p["workers"], 1, 4)
    require(type(p["jobs"]) is list and 2 <= len(p["jobs"]) <= 6, BAD)
    ordered, predecessors = [], set()
    for i, row in enumerate(p["jobs"]):
        fields(row, "tool subject task count after")
        shape(row, i)
        if row["tool"] == "research_export":
            require(row["after"] is not None and ordered[row["after"]]["tool"] == "research", BAD)
        fmt.text(row["task"], 240)
        fmt.text(row["subject"], LIMITS[row["tool"]], optional=True)
        require(row["task"] in p["goal"] and row["subject"] in row["task"], BAD)
        if row["after"] is not None:
            predecessors.add(row["after"])
        ordered.append({k: row[k] for k in ("tool", "subject", "task", "count", "after")})
    require(p["workers"] <= len(ordered)-len(predecessors), BAD)
    return digest(encode(["queue.review.v1", p["goal"], p["model"], p["workers"], ordered]))


class Proof:
    def __init__(self, base, *, algorithm=fmt.work.SOFTWARE):
        self.root = fmt.directory(base)
        require(type(algorithm) is str and algorithm in fmt.work.ALGORITHMS, "unsupported signing profile")
        self.algorithm = algorithm
        self.schemas = fmt.work.validators()
        self.signer = None
        self.seen = set()
        self.total = 0

    def read(self, prefix, anchor, count=None):
        integer(anchor["count"], 1, 1024)
        fmt.anchor(anchor, count or anchor["count"], self.schemas, algorithm=self.algorithm)
        self.signer = self.signer or anchor["public_key"]
        require(self.signer == anchor["public_key"], "different signing identity")
        for field in ("run", "nonce", "final_hash"):
            require(anchor[field] not in self.seen, "reused run, nonce or terminal digest")
            self.seen.add(anchor[field])
        folder = fmt.directory(self.root / (prefix + "-" + anchor["run"]))
        if prefix in ("queue", "handoff"):
            expected = {"anchor.json", "receipts.jsonl"}
            if prefix == "handoff":
                expected.add("commitments.json")
            fmt.inventory(folder, expected)
        disk = parse(fmt.load(folder / "anchor.json", 4096))
        fmt.anchor(disk, anchor["count"], self.schemas, algorithm=self.algorithm)
        require(disk == anchor, "pin differs from local anchor")
        data = fmt.load(folder / "receipts.jsonl", 4*1024*1024)
        self.total += len(data)
        require(self.total <= 32*1024*1024, "receipt budget exceeded")
        line = data.partition(b"\n")[0]
        require(0 < len(line) <= 35000, "invalid envelope size")
        first = parse(binary(parse(line)["body"]))
        plan, policy = first["plan_hash"], first["policy_proof"]
        binary(plan, 32)
        binary(policy, 32)
        rows = fmt.ledger(data, anchor, plan, policy, self.schemas, algorithm=self.algorithm)
        return folder, plan, policy, rows

    def handoff(self, event, kind, before):
        anchor = event["anchor"]
        folder, commitment, policy, rows = self.read("handoff", anchor, 1)
        raw = fmt.load(folder / "commitments.json", 65536)
        tool = "queue." + kind
        after = digest(encode([tool, anchor["run"], commitment, before]))
        require(policy == HANDOFF and digest(raw) == commitment
                and rows == [(tool, "observed", before, after)], "invalid handoff commitment")
        result = parse(raw)
        integer(result["v"], 1, 1)
        return result


def continuity(rows):
    require(all(a[3] == b[2] for a, b in zip(rows, rows[1:])), "state flow broken")


def signed_proposal(proof, anchor, p):
    _, plan, policy, rows = proof.read("queue", anchor, 3)
    continuity(rows)
    require(policy == PLAN and rows[0][2] == plan and [r[:2] for r in rows] ==
            [("queue.propose", "prepared"), ("queue.response", "observed"),
             ("queue.review", "prepared")], "invalid planner receipt")
    if p is not None:
        require(rows[-1][3] == proposal_commitment(p), "proposal does not match the signed response")


def research(rows, plan, policy, subject, run, count):
    require(len(rows) == 5 and policy == fmt.SOURCE_POLICY and rows[4][:3] ==
            ("research.collection", "observed", plan), BAD)
    for i, provider in enumerate(fmt.PROVIDERS):
        require(rows[i][:3] == (f"research.{provider}.get", "prepared", plan)
                and rows[i+2][0] == f"research.{provider}.index"
                and rows[i+2][2] == rows[i][3] and rows[i+2][1] in ("observed", "failed"), BAD)
        if rows[i+2][1] == "failed":
            require(rows[i+2][3] == digest(b"index unavailable"), BAD)
    require(any(s[1] == "observed" for s in rows[2:4]), BAD)
    if subject is not None:
        terms = [r[3] for r in rows[:2]]
        sizes = range(1, 61) if count is None else (count,)
        require(any(terms == fmt.requests(subject, n) and plan ==
                    digest(encode(["research/v1", run, subject, n, terms])) for n in sizes), BAD)


def photos(rows, plan, policy, subject, count):
    require(policy == digest(b"commons.thumbnails.v1")
            and rows[0][:3] == ("gallery.search", "observed", plan)
            and rows[-1][:3] == ("gallery.finish", "verified", plan), BAD)
    states, attempts, agents, written = {}, {}, {}, set()
    for tool, status, before, after in rows[1:-1]:
        m = re.fullmatch(r"gallery\.(pick|fetch|duplicate|write)\.(0|[1-9][0-9]?)\.(0|[1-9][0-9]?)", tool)
        require(m, BAD)
        op, slot, agent = m[1], int(m[2]), int(m[3])
        require(slot < count and agents.setdefault(slot, agent) == agent, BAD)
        stage, expected = states.get(slot, ("pick", rows[0][3]))
        require(before == expected and (stage == op or (stage == "write" and op == "duplicate")), BAD)
        if op == "pick":
            attempts[slot] = attempts.get(slot, 0)+1
            require(status == "applied" and attempts[slot] <= 3, BAD)
            states[slot] = ("fetch", after)
        elif op == "fetch" and status == "observed":
            states[slot] = ("write", after)
        elif op == "write":
            require(status == "verified" and after not in written, BAD)
            states[slot] = ("done", after)
            written.add(after)
        else:
            require((op, status) in (("duplicate", "blocked"), ("fetch", "failed")) and before == after, BAD)
            states[slot] = ("pick", rows[0][3])
    require(len(written) == count, BAD)
    def matches(n):
        if not all(a == i % n for i, a in agents.items()):
            return False
        if subject is None:
            return True
        fields = dict(v=1, provider="Wikimedia Commons", query=subject, count=count, workers=n, policy="commons.thumbnails.v1")
        return plan in (digest(encode(fields)), digest(encode(dict(sorted(fields.items())))))
    require(any(matches(n) for n in range(1, count+1)), BAD)


def work_result(rows, external):
    require(rows[0][:2] == ("work.approve", "prepared") and rows[0][2] == rows[0][3]
            and rows[-1][:2] == ("work.complete", "verified") and rows[-1][2] == rows[-1][3], BAD)
    tools, state = {}, {}
    for tool, status, before, after in rows[1:-1]:
        m = re.fullmatch(r"work\.([0-5])\.(mcp|edit|inspect|table|report|checklist|mail|page)"
                         r"\.(prepare|response|draft|write|readback)", tool)
        require(m, BAD)
        slot, kind, op = int(m[1]), m[2], m[3]
        require(tools.setdefault(slot, kind) == kind, BAD)
        previous = state.get(slot)
        if op == "prepare":
            require(previous is None and status == "prepared", BAD)
        elif op in ("response", "draft"):
            require(previous == "prepare" and (op == "response") == (kind == "mcp")
                    and status == "observed", BAD)
        elif op == "write":
            require(status == "prepared" and
                    (previous == "response" if kind == "mcp" else previous in ("prepare", "draft")), BAD)
        else:
            require(previous == "write" and status == "verified" and before == after, BAD)
        state[slot] = op
    require(sorted(state) == list(range(len(state))) and set(state.values()) == {"readback"}
            and ("mcp" in tools.values()) == external, BAD)


def native(proof, a, job, subject, files_with_host=None, *, link=None, legacy_research=False):
    name, count = job["tool"], job["count"]
    require(name in PREFIX and (subject is None or subject.strip()), BAD)
    folder, plan, policy, rows = proof.read(PREFIX[name], a)
    if name == "research":
        research(rows, plan, policy, subject, a["run"], None if legacy_research else count)
        if files_with_host is not None:
            require(subject is not None, BAD)
            fmt.verify_sources(folder, a, algorithm=proof.algorithm, queue_source=True)
        return a
    if files_with_host is not None:
        if __package__:
            from .queue_files import check
        else:
            from queue_files import check
        check(folder, a, job, subject, rows, files_with_host, policy, plan,
              algorithm=proof.algorithm, link=link)
    if name == "photos":
        return photos(rows, plan, policy, subject, count)
    continuity(rows)
    ops = [(r[0], r[1]) for r in rows]
    if name in SIMPLE:
        a1, b1, a2, b2, expected = SIMPLE[name]
        require(policy == expected and ops == [(a1, b1), (a2, b2)], BAD)
        if name == "local":
            require(rows[0][2:] == (digest(b"pending"), plan), BAD)
        else:
            require(rows[0][2] == rows[0][3], BAD)
        return
    if name in ("approval", "files"):
        require(rows[0][2] == plan, BAD)
        return work_result(rows, name == "approval")
    if name == "control":
        require(len(ops) == 4 and ops[:2] == [("access.review", "prepared"),
                ("access.preflight", "verified")] and rows[0][3] == plan
                and ops[-1] == ("access.readback", "verified") and ops[2][1] == "prepared"
                and re.fullmatch(r"access\.(invoke|select|toggle|expand|collapse|write)", ops[2][0]), BAD)
        return
    require(rows[0][2] == plan == rows[0][3], BAD)
    if name == "calculator":
        require(ops[0] == ("host.start", "prepared")
                and ops[-1] == ("windows.0.Calculator.equalButton", "verified")
                and all(s == "observed" and op.startswith("windows.0.Calculator.") for op, s in ops[1:-1]), BAD)
        body = [op.split(".")[-1] for op, _ in ops[1:-1]]
        require(body and body[0] == "open", BAD)
        expression = "".join({"plusButton": "+", "minusButton": "-", "multiplyButton": "*"}.get(op,
                             op[3] if re.fullmatch("num[0-9]Button", op) else "!") for op in body[1:])
        require(re.fullmatch(r"(?:0|[1-9][0-9]{0,5})[+*-](?:0|[1-9][0-9]{0,5})", expression)
                and scope(name, expression, 1) == job["scope_hash"], BAD)
        if files_with_host:
            if __package__:
                from .queue_files import calculate
            else:
                from queue_files import calculate
            return list(calculate(expression))[-1][1]
        return None
    if name == "notepad":
        require(ops[:3] == [("notepad.approve", "prepared"), ("notepad.open", "observed"),
                            ("notepad.populate", "observed")] and
                ops[3:-2] in ([], [("notepad.show", "observed")]) and
                ops[-2:] == [("notepad.draft", "observed"), ("notepad.snapshot", "verified")], BAD)
        require(rows[1][3] == digest(b"") and rows[2][3] == rows[-2][3] == rows[-1][3], BAD)
        if subject is not None:
            require(digest(subject.encode()) == rows[-1][3], BAD)
        return
    require(name == "office", BAD)
    app = next((v for v in ("Word", "Excel") if scope(name, v, 1) == job["scope_hash"]), None)
    prefix = f"office.{app}."
    require(app and ops[:2] == [("office.approve", "prepared"), (prefix+"open", "observed")]
            and ops[-3:] == [(prefix+"populate", "observed"), (prefix+"save", "verified"),
                            ("office.complete", "verified")] and rows[1][3] == digest(b""), BAD)
    middle = ops[2:-3]
    for step, limit in (("uncover", 1), ("show", 16)):
        require(middle.count((prefix+step, "observed")) <= limit, BAD)
    require(all(op in (prefix+"uncover", prefix+"show") and s == "observed" for op, s in middle), BAD)
    saved = [None, rows[-2][3]] if app == "Word" else [rows[-2][3], None]
    require(rows[-1][3] == digest(encode(saved)), BAD)


def research_export(proof, evidence, parent, topic, count, subject):
    """Require the accepted parent, complete DOI order and actual saved outputs."""
    fmt.text(subject, LIMITS["research_export"])
    folder, plan, policy, rows = proof.read("research", evidence, 11)
    require(policy == fmt.BUNDLE_POLICY and rows[0][2] == parent["final_hash"], BAD)
    collection = proof.root / ("research-" + parent["run"])
    pin = dict(anchor=evidence, source_anchor=parent, plan_hash=plan)
    report = fmt._verify_manifest(folder, pin, collection, algorithm=proof.algorithm, queue_terms=(topic, count))
    require(report["complete"] and report["selected"] == count and report["full_collection_reconstructed"], BAD)
    return digest(("queue.result.v2/research_export/" + parent["final_hash"] + "/" +
                   digest(subject.encode())).encode())


def linked_value(event, revision, revision_hash, rows, accepted, results, proof):
    fields(event, "kind anchor revision source slot")
    i, dep = event["slot"], event["source"]
    integer(i, 1, len(rows)-1)
    integer(dep, 0, i-1)
    require(event["revision"] == revision and i not in accepted and dep in accepted
            and rows[i].get("input") == "calculator_result" and rows[i]["after"] == dep
            and rows[dep]["tool"] == "calculator" and dep in results, BAD)
    observed, value = results[dep]
    require(type(value) is str, "a linked value needs a pinned Calculator replay")
    doc = proof.handoff(event, "result", accepted[dep])
    integer(doc["slot"], 1, len(rows)-1)
    integer(doc["source"], 0, i-1)
    integer(doc["expires_utc_ms"], 1, 2**64-1)
    require(doc == dict(v=1, revision=revision_hash, source=dep, slot=i, evidence=observed,
                        acceptance=accepted[dep], job=rows[i]["job_hash"],
                        value=digest(value.encode()), expires_utc_ms=doc["expires_utc_ms"]), BAD)
    return dict(slot=i, anchor=event["anchor"]["final_hash"], value=value, expires=doc["expires_utc_ms"])


def _verify(workspace, pin_path, files_with_host=None, *, algorithm=fmt.work.SOFTWARE,
            links_with_host=None, legacy_research=False):
    require(type(legacy_research) is bool, "invalid research mode")
    if files_with_host is not None:
        binary(files_with_host, 32)
    if links_with_host is not None:
        binary(links_with_host, 32)
        require(files_with_host is None or links_with_host == files_with_host, BAD)
    host = links_with_host or files_with_host
    proof = Proof(workspace, algorithm=algorithm)
    name, raw = Path(pin_path), os.fspath(pin_path)
    require(not raw.startswith(("//", "\\\\")) and name.name and ":" not in name.name, "invalid external pin")
    path = fmt.directory(name.parent) / name.name
    require(not path.is_relative_to(proof.root), "use an independent external pin")
    pin = parse(fmt.load(path, 1024*1024))
    fields(pin, "v source events" + (" proposal" if "proposal" in pin else ""))
    integer(pin["v"], 1, 1)
    source, proposal = pin["source"], pin.get("proposal")
    if source is not None and "anchor" in source:
        require("proposal" not in pin, "ambiguous proposal")
        proposal = dict(source)
        source = proposal.pop("anchor")
    if source is not None:
        signed_proposal(proof, source, proposal)
    else:
        require(proposal is None, "missing proposal anchor")
    origin = source["final_hash"] if source else None
    previous, revision = origin, None
    rows, accepted, subjects = [], {}, []
    results, pending, derived, linked = {}, None, 0, 0
    revisions, decisions, exports, redacted = 0, 0, 0, False
    events = pin["events"]
    require(type(events) is list and 0 <= len(events) <= 256 and (events or source), "empty or unbounded journal")
    for event in events:
        kind = event["kind"]
        if kind == "revision":
            fields(event, "kind anchor jobs")
            items = event["jobs"]
            require(type(items) is list and 2 <= len(items) <= 6, BAD)
            next_rows, inherited, subjects = [], {}, []
            for index, job in enumerate(items):
                shape(job, index)
                if job["tool"] == "research_export":
                    dep = job["after"]
                    require(not legacy_research and dep is not None and next_rows[dep]["tool"] == "research"
                            and subjects[dep] is not None and "subject" in job, BAD)
                if legacy_research and job["tool"] == "research":
                    require(job["count"] == 1, BAD)
                if "subject" in job:
                    projected = projection(job, index, legacy_research=legacy_research)
                    if "input" in projected:
                        dep = job["after"]
                        require(next_rows[dep]["tool"] == "calculator" and subjects[dep] is not None
                                and re.fullmatch(r"(?:0|[1-9][0-9]{0,5}) *[+*×−-] *(?:0|[1-9][0-9]{0,5})",
                                                 subjects[dep].strip()), BAD)
                else:
                    fields(job, "tool count after job_hash scope_hash")
                    redacted = True
                    binary(job["job_hash"], 32)
                    binary(job["scope_hash"], 32)
                    projected = job
                subjects.append(job.get("subject"))
                if index in accepted and rows[index] == projected and (
                        job["after"] is None or job["after"] in inherited):
                    inherited[index] = accepted[index]
                next_rows.append(projected)
            doc = proof.handoff(event, kind, previous or MANUAL)
            expected = dict(v=1, origin=origin, previous=previous,
                            jobs=[r["job_hash"] for r in next_rows],
                            accepted=[[i, h] for i, h in inherited.items()])
            require(doc == expected, "revision differs from approved rows or inherited prerequisites")
            for slot, _ in doc["accepted"]:
                integer(slot, 0, len(next_rows)-1)
            rows, accepted = next_rows, inherited
            results = {i: record for i, record in results.items() if i in inherited}
            pending = None
            revision = event["anchor"]["run"]
            previous = event["anchor"]["final_hash"]
            revisions += 1
        elif kind == "result":
            require(revision is not None and host is not None, "result links need a trusted helper hash")
            pending = linked_value(event, revision, previous, rows, accepted, results, proof)
            derived += 1
        else:
            require(kind == "accept" and revision is not None, BAD)
            fields(event, "kind anchor revision slot evidence")
            i, evidence = event["slot"], event["evidence"]
            integer(i, 0, len(rows)-1)
            require(event["revision"] == revision and i not in accepted, "duplicate or stale acceptance")
            row = rows[i]
            dep = row["after"]
            require(dep is None or dep in accepted, "unaccepted prerequisite")
            link = None
            if row.get("input") == "calculator_result":
                require(pending is not None and pending["slot"] == i and host is not None, BAD)
                link, pending = pending, None
                linked += 1
            strict = host if link or row["tool"] == "calculator" and subjects[i] is not None else files_with_host
            observed_scope = row["scope_hash"]
            if row["tool"] == "research_export":
                observed_scope = research_export(proof, evidence, results[dep][1], subjects[dep],
                                                 rows[dep]["count"], subjects[i])
                exports += 1
                value = None
            else:
                value = native(proof, evidence, row, link["value"] if link else subjects[i], strict,
                               link=link, legacy_research=legacy_research)
            doc = proof.handoff(event, kind, evidence["final_hash"])
            binary(doc["summary"], 32)
            integer(doc["slot"], 0, len(rows)-1)
            expected = dict(v=1, revision=previous, slot=i, job=row["job_hash"],
                            requires=accepted.get(dep), evidence=evidence["final_hash"],
                            observed_scope=observed_scope, summary=doc["summary"])
            if link:
                expected["result"] = expected["observed_scope"] = link["anchor"]
            require(doc == expected, BAD)
            accepted[i] = event["anchor"]["final_hash"]
            results[i] = evidence["final_hash"], value
            decisions += 1
    return dict(complete=bool(rows) and len(accepted) == len(rows), revisions=revisions,
                proposal_signed=source is not None, proposal_contents_bound=proposal is not None,
                revision_subjects_recomputed=bool(rows) and not redacted, accepted_events=decisions,
                current_slots=len(rows), accepted_slots=sorted(accepted), revision=revision,
                source_files_checked=files_with_host is not None and decisions > 0, operator_presence_checked=False,
                linked_previews_checked=derived, linked_outputs_checked=linked,
                legacy_research=legacy_research, research_exports_checked=exports,
                wall_time_verified=False, factual_accuracy_checked=False, algorithm=algorithm,
                hardware_attested=False)


def verify(workspace, pin_path, *, files_with_host=None, algorithm=fmt.work.SOFTWARE,
           links_with_host=None, legacy_research=False):
    try:
        return _verify(workspace, pin_path, files_with_host, algorithm=algorithm,
                       links_with_host=links_with_host, legacy_research=legacy_research)
    except (UnicodeError, ValueError, KeyError, TypeError, OSError, RecursionError, OverflowError, IndexError):
        raise Rejected("incomplete or malformed queue evidence") from None


def main():
    parser = argparse.ArgumentParser(description="Verify offline signed queue handoffs")
    parser.add_argument("workspace")
    parser.add_argument("pin")
    fmt.work.algorithm_arg(parser)
    parser.add_argument("--files-with-host", help="verify all Calculator, Notepad and Commons outputs with a pinned helper hash")
    parser.add_argument("--links-with-host", help="pin the helper for Calculator and linked Notepad results in a mixed plan")
    parser.add_argument("--legacy-research", action="store_true", help="explicitly accept historical research placeholders")
    args = parser.parse_args()
    try:
        result = verify(args.workspace, args.pin, files_with_host=args.files_with_host, algorithm=args.algorithm,
                        links_with_host=args.links_with_host, legacy_research=args.legacy_research)
    except Rejected:
        print("Queue rejected. Check the trusted pin and evidence copies.", file=sys.stderr)
        return 1
    print(json.dumps(result, indent=2))
    return 0 if result["complete"] else 2


if __name__ == "__main__":
    sys.exit(main())
