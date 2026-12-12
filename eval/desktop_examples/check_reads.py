# SPDX-License-Identifier: MIT
"""Verify a completed public-read plan and its children on a stationary disk.

The pin is independent of the inspected evidence folder. Pin the reviewed
manifest digest, parent anchor, and child anchors in task order. Use
--commitments-only for a redacted set containing no public gallery files.
Neither profile opens network connections. The checks bind the provider
requests and collection hash. They do not verify article contents, relevance,
human consent, timing, network origin, or hardware attestation.
"""
import argparse
import json
import sys

if __package__:
    from . import check_queue as q
    from . import queue_files
else:
    import check_queue as q
    import queue_files

fmt = q.fmt
digest, require, integer = fmt.digest, fmt.require, fmt.integer
encode, parse, Rejected = fmt.encode, fmt.parse, fmt.work.Rejected
POLICY = digest(b"public-reads.v1/commons-thumbnail/crossref-openalex-index/independent/no-follow/no-private-input")
BAD = "unconfirmed public reads"


def validate(plan):
    fmt.fields(plan, "schema id requested workers jobs")
    require(plan["schema"] == "public-reads.v1" and fmt.RUN.fullmatch(plan["id"]), BAD)
    jobs = plan["jobs"]
    require(type(jobs) is list and 1 <= len(jobs) <= 4, BAD)
    integer(plan["requested"], 0, 12)
    seen, caps = set(), []
    totals = dict(photos=0, research=0)
    for i, job in enumerate(jobs):
        fmt.fields(job, "index tool query count workers")
        integer(job["index"], i, i)
        tool, term, n = job["tool"], job["query"], job["count"]
        require(tool in totals, BAD)
        photos = tool == "photos"
        fmt.text(term, 88 if photos else 120)
        require(term == term.strip() and term[0].isalnum() and "  " not in term
                and any(c.isalpha() for c in term)
                and all(c.isalnum() or c in " -'’" for c in term)
                and len(term.split()) <= (12 if photos else 16), BAD)
        key = (tool, term.lower())
        require(key not in seen, BAD)
        seen.add(key)
        integer(n, 1, 12 if photos else 60)
        totals[tool] += n
        caps.append(n if photos else 2)
    require(totals["photos"] <= 12 and totals["research"] <= 60, BAD)
    count = min(sum(caps), plan["requested"] or 12)
    integer(plan["workers"], count, count)
    allocation = [1]*len(jobs)
    while sum(allocation) < count:
        for i, cap in enumerate(caps):
            if sum(allocation) < count and allocation[i] < cap:
                allocation[i] += 1
    for j, assigned in zip(jobs, allocation):
        integer(j["workers"], assigned, assigned)


def child(proof, pin, job, commitments):
    tool, term, count = (job[k] for k in ("tool", "query", "count"))
    folder, plan, policy, rows = proof.read(tool, pin)
    if tool == "research" or commitments:
        fmt.inventory(folder, {"receipts.jsonl", "anchor.json"})
    if tool == "research":
        queries = fmt.requests(term, count)
        require(plan == digest(encode(["research/v1", pin["run"], term, count, queries]))
                and [r[3] for r in rows[:2]] == queries, BAD)
        q.research(rows, plan, policy, term, pin["run"])
        return
    expected = dict(count=count, policy="commons.thumbnails.v1", provider="Wikimedia Commons",
                    query=term, v=1, workers=job["workers"])
    require(digest(encode(expected)) == plan, BAD)
    q.photos(rows, plan, policy, term, count)
    if not commitments:
        queue_files.check(folder, pin, job, term, rows, None, policy, plan, algorithm=proof.algorithm)


def _verify(directory, pin_path, commitments, algorithm):
    proof = q.Proof(directory, algorithm=algorithm)
    pin = fmt.external(pin_path, proof.root)
    fmt.fields(pin, "anchor children plan_hash")
    children = pin["children"]
    require(type(children) is list and 1 <= len(children) <= 4, BAD)
    a, n = pin["anchor"], len(children)
    folder, plan_hash, policy, rows = proof.read("reads", a, 2*n+2)
    fmt.inventory(folder, {"anchor.json", "plan.json", "results.json", "receipts.jsonl"})
    manifest = fmt.load(folder/"plan.json", 65536)
    output = fmt.load(folder/"results.json", 65536)
    require(policy == POLICY and digest(manifest) == plan_hash == pin["plan_hash"], BAD)
    plan = parse(manifest)
    results = json.loads(output.decode("utf-8"), object_pairs_hook=fmt.work.unique,
                         parse_float=fmt.work.invalid_number, parse_constant=fmt.work.invalid_number)
    require(manifest == encode(plan) and output == encode(results), BAD)
    validate(plan)
    require(type(results) is list and len(results) == len(plan["jobs"]) == n, BAD)
    require(rows[0] == ("reads.plan", "prepared", digest(b"public-reads.initial"), plan_hash)
            and rows[-1] == ("reads.results", "verified", plan_hash, digest(output)), BAD)
    expected = []
    for i, (job, result, child_pin) in enumerate(zip(plan["jobs"], results, children)):
        fmt.fields(result, "index delivered complete anchor")
        integer(result["index"], i, i)
        integer(result["delivered"], job["count"], job["count"])
        fmt.anchor(result["anchor"], child_pin["count"], proof.schemas, algorithm=algorithm)
        require(result["complete"] is True and result["anchor"] == child_pin, BAD)
        lane = digest(encode(job))
        require(rows[1+i] == (f"reads.{i}.prepare", "prepared", plan_hash, lane), BAD)
        expected.append((f"reads.{i}."+job["tool"], "observed", lane, digest(encode(result))))
        child(proof, child_pin, job, commitments)
    # Independent jobs attest completion in observed order.
    require(sorted(rows[n+1:-1]) == sorted(expected), BAD)
    return dict(verified=True, jobs=n, workers=plan["workers"], algorithm=algorithm,
                records=sum(b["count"] for b in [a, *children]),
                gallery_files_checked=not commitments and any(j["tool"] == "photos" for j in plan["jobs"]),
                hardware_attested=False, research_content_verified=False,
                overlap_verified=False, remote_source_verified=False)


def verify(directory, pin_path, *, commitments_only=False, algorithm=fmt.work.SOFTWARE):
    try:
        return _verify(directory, pin_path, commitments_only, algorithm)
    except Rejected:
        raise
    except (OSError, KeyError, TypeError, ValueError, OverflowError, RuntimeError, IndexError):
        raise Rejected("malformed or missing evidence") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory")
    parser.add_argument("pin")
    parser.add_argument("--commitments-only", action="store_true")
    fmt.work.algorithm_arg(parser)
    args = parser.parse_args()
    try:
        print(json.dumps(verify(args.directory, args.pin, commitments_only=args.commitments_only,
                                algorithm=args.algorithm), indent=2))
    except Rejected:
        sys.exit("Public reads rejected. Check the evidence, signing profile and independent pin.")


if __name__ == "__main__":
    main()
