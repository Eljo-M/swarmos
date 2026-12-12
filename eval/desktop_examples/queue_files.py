# SPDX-License-Identifier: MIT
"""Strict output profiles for the Calculator and public photo queue tools.

Apply to stationary local folders only, with a trusted external helper hash.
The replay contains target coordinates, not screen pixels. A successful replay
check binds the observed readbacks and display to the approvals. It cannot
establish the authenticity of the source process or its runtime environment.
"""
from io import BytesIO
import re

if __package__:
    from . import check_research as core
else:
    import check_research as core
from receipt_verifier.verify import verify as audit, Rejected as AuditFailure

digest, encode, require, integer = core.digest, core.encode, core.require, core.integer
DISPLAY = "id x y width height primary dpi"
SAMPLE = "slot role action x y elapsed_ms readback_hash"


def ordered(item, names):
    core.fields(item, names)
    return {key: item[key] for key in names.split()}


def calculate(text):
    found = re.fullmatch(r"(0|[1-9]\d{0,5})([+*-])(0|[1-9]\d{0,5})", text, re.ASCII)
    require(found is not None, "invalid expression")
    left, sign, right = found.groups()
    a, b = int(left), int(right)
    result = {"+": a+b, "-": a-b, "*": a*b}[sign]
    op = {"+": "plusButton", "-": "minusButton", "*": "multiplyButton"}[sign]
    yield "open", "0"
    for i, digit in enumerate(left):
        yield "num"+digit+"Button", left[:i+1]
    yield op, left
    for i, digit in enumerate(right):
        yield "num"+digit+"Button", right[:i+1]
    yield "equalButton", str(result)


def calculator(history, rows, host_sha256, expression, policy, plan):
    core.fields(history, "version mode display events")
    integer(history["version"], 1, 1)
    require(history["mode"] == "calculator", "wrong Windows replay type")
    d = ordered(history["display"], DISPLAY)
    require(type(d["primary"]) is bool and type(d["id"]) is str
            and re.fullmatch(r"\\\\\.\\DISPLAY[0-9]{1,10}", d["id"]), "invalid work area")
    integer(d["dpi"], 72, 480)
    for axis, length in [("x", "width"), ("y", "height")]:
        integer(d[length], 1, 65535)
        integer(d[axis], -1000000, 1000000-d[length])
    core.binary(host_sha256, 32)
    require(digest(encode(["calculator", host_sha256, "approved-once", d])) == policy,
            "helper or display does not match the approved policy")
    require(any(digest(encode([policy, digest((expression+"\n"+suffix).encode()), None])) == plan
                for suffix in ("", d["id"]+"\n")), "expression differs from the approved plan")
    events = history["events"]
    expected = list(calculate(expression))
    require(type(events) is list and len(events) == len(expected) == len(rows)-1, "incomplete calculation")
    elapsed = 0
    for event, (op, text), row in zip(events, expected, rows[1:]):
        event = ordered(event, SAMPLE)
        integer(event["slot"], 0, 0)
        require(event["role"] == "Calculator" and event["action"] == op and
                event["readback_hash"] == digest(text.encode()), "unexpected button or display value")
        integer(event["elapsed_ms"], elapsed, 46000)
        elapsed = event["elapsed_ms"]
        integer(event["x"], d["x"], d["x"]+d["width"]-1)
        integer(event["y"], d["y"], d["y"]+d["height"]-1)
        require(row[0] == "windows.0.Calculator."+op
                and row[1] == ("verified" if op == "equalButton" else "observed")
                and row[3] == digest(encode(["swarmos.windows.event.v1", "calculator", d, event])),
                "event outside the signed history")


def check(folder, anchor, job, subject, rows, host_sha256, policy, plan, *, algorithm=core.work.SOFTWARE):
    # Use the profile independently selected for the whole handoff, including
    # the second, file-aware verification of the Commons receipt stream.
    core.work.pinned_checker(algorithm, anchor["public_key"])
    name = job["tool"]
    require(subject is not None, "source file checks need the reviewed input")
    require(name in ("calculator", "photos"), "no strict file profile for that tool")
    inventory = {"anchor.json", "receipts.jsonl"}
    if name == "calculator":
        core.inventory(folder, inventory | {"desktop.json"})
        history = core.parse(core.load(folder / "desktop.json", 65536))
        expression = subject.replace(" ", "").replace("×", "*").replace("−", "-")
        calculator(history, rows, host_sha256, expression, policy, plan)
        return
    items = {"plan.json", "photos.json", "candidates.json"}
    items.update(f"{i+1:02d}.jpg" for i in range(job["count"]))
    core.inventory(folder, inventory | items)
    # Enforce regular single-link inputs before invoking the shared verifier.
    for file in items:
        core.load(folder / file, 4*1024*1024)
    try:
        report = audit(BytesIO(core.load(folder/"receipts.jsonl", 4*1024*1024)),
                       **anchor, algorithm=algorithm, gallery=folder, plan_sha256=plan,
                       candidates_sha256=rows[0][3], gallery_retries=True)
        require(report["verified"] and report["gallery_photos"] == job["count"]
                and report["gallery_manifest_sha256"] == rows[-1][3], "photo outputs differ")
    except AuditFailure:
        raise core.work.Rejected("invalid source gallery") from None
