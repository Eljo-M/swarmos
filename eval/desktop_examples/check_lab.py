# SPDX-License-Identifier: MIT
"""Offline Project Lab test and optional repair proof checker.

Use a trusted checkout, a stationary local copy, and a separate trusted pin
{anchor,plan_hash,draft_hash,policy} captured during review and completion.
The policy is an opaque commitment. Do not derive trust from the recording.
Use --parent and --parent-pin together to check the preceding failed run.
Without the pair, a reference to its anchor is only a commitment. Select
--algorithm ES256-TPM-PCP only if independently required by signing policy.

Optionally bind the exact tested draft to a successful generation via
--generation and --generation-pin {anchor,draft_hash,model}. Any edits
between generation and testing break this check. A generated repair needs
both parent inputs. Intermediate requests and replies are commitments only.
Use --export and --export-pin {anchor} to check the saved files against
a passing test. Windows additionally requires the original untrusted-file
markers on NTFS. Elsewhere this checks ordinary file bytes only.

Exit status 0 means both recorded test suites passed. Status 2 means valid
evidence of failed tests. Status 1 means the evidence was rejected.

Drafts, tests and screenshots may contain private data. Never share a run
without inspecting it locally. This checker has no access to the original
user's session secrets and cannot certify redaction. It never executes files,
renders images, contacts a model or prints input strings. A valid recording
does not establish hardware attestation, historical approval, actual guest
isolation, model authorship, screen content or correctness beyond the
signed observations. It cannot verify that two guest processes overlapped.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import re
import struct
import sys
import zlib

if __package__:
    from . import check_browser as browser
else:
    import check_browser as browser

fmt, work = browser.fmt, browser.work
require, digest, encode, load = fmt.require, fmt.digest, fmt.encode, fmt.load
integer, binary, parse = fmt.integer, fmt.binary, fmt.parse
PROFILE = "swarmos.lab.test.v1"
GENERATION = "swarmos.lab.generate.v1"
EXPORT = "swarmos.lab.export.v1"
GENERATION_POLICY = digest((GENERATION + "/local-gguf/no-tools/code-as-data/no-auto-run/repair-locked-tests").encode())
EXPORT_POLICY = digest((EXPORT + "/local-new-only/zone3/no-launch").encode())
ZONE = b"[ZoneTransfer]\r\nZoneId=3\r\n"
FILES = {"plan.json", "draft.json", "seat-0.json", "seat-1.json", "receipts.jsonl", "anchor.json"}
BODY = ("v run seq nonce plan_hash pre_state_hash post_state_hash tool_invocations "
        "policy_proof rollback_pointer previous merkle_root status")
GLOBAL = ("blocked", "script", "assets", "timeout")
FAILURES = ("missing", "ambiguous", "hidden", "unsupported", "timeout", "mismatch")
PNG_LIMIT = 480 * 1024
UNSAFE = re.compile(r"[\x00-\x08\x0b-\x1f\x7f\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]")


def ordered(obj, keys):
    require(type(obj) is dict and list(obj) == keys.split(), "wrong struct layout")


def compact(raw, keys):
    value = parse(raw)
    ordered(value, keys)
    require(encode(value) == raw, "noncanonical JSON")
    return value


def validate_anchor(anchor, schemas, algorithm):
    fmt.fields(anchor, browser.ANCHOR_KEYS)
    integer(anchor["count"], 4, 24)
    fmt.anchor(anchor, anchor["count"], schemas, algorithm=algorithm)


def draft_data(raw, plan):
    draft = compact(raw, "goal html css js steps")
    goal, steps = draft["goal"], draft["steps"]
    require(type(goal) is str and not UNSAFE.search(goal) and 3 <= len(goal.strip()) <= len(goal) <= 1200,
            "invalid goal")
    assets = []
    for field in ("html", "css", "js"):
        value = draft[field]
        require(type(value) is str and value.strip() and not UNSAFE.search(value) and len(value.encode()) <= 49152,
                "invalid source file")
        assets.append(digest(value.encode()))
    require(plan["assets"] == assets, "asset commitment mismatch")
    require(type(steps) is list and 1 <= len(steps) <= 10, "wrong test count")
    for step in steps:
        ordered(step, "op id text")
        op, name, text = step["op"], step["id"], step["text"]
        require(op in ("click", "fill", "text", "value") and type(name) is str
                and re.fullmatch("[A-Za-z][A-Za-z0-9_-]{0,63}", name), "unsupported test")
        require(type(text) is str and not UNSAFE.search(text) and len(text) <= 256 and (op != "click" or text == ""),
                "invalid expected value")
    require(any(s["op"] in ("text", "value") for s in steps), "no assertion")
    require(digest(encode(steps)) == plan["steps_hash"], "wrong test commitment")
    return draft


def validate_image(value, view):
    require(type(value) is str and 0 < len(value) <= 4 * (PNG_LIMIT // 3), "invalid screenshot size")
    raw = base64.b64decode(value, validate=True)
    require(len(raw) <= PNG_LIMIT and base64.b64encode(raw).decode() == value, "noncanonical screenshot")
    browser.png(raw, view)


def observation(row, spec, view, ok, mismatch):
    ordered(row, "op id ok actual_hash box")
    require(row["ok"] is ok and row["id"] == spec["id"] and row["op"] == spec["op"],
            "wrong operation or status")
    box = row["box"]
    if box is None:
        require(not ok and not mismatch, "missing measured target")
    else:
        require(type(box) is list and len(box) == 4, "invalid target")
        for pos, size, extent in zip(box[:2], box[2:], view):
            integer(pos, 0, extent - 1)
            integer(size, 1, extent - pos)
    actual = row["actual_hash"]
    if (ok or mismatch) and row["op"] != "click":
        binary(actual, 32)
        require((actual == digest(spec["text"].encode())) is ok, "wrong readback")
    else:
        require(not mismatch and actual is None, "invalid readback claim")


def seat(raw, slot, steps):
    data = compact(raw, "slot width height code step results elapsed_ms image")
    view = browser.VIEWS[slot]
    integer(data["slot"], slot, slot)
    for key, bound in zip(("width", "height"), view):
        integer(data[key], bound, bound)
    integer(data["elapsed_ms"], 0, 25000)
    code, index, rows = data["code"], data["step"], data["results"]
    require(type(rows) is list and len(rows) <= len(steps), "invalid result count")
    passed = code == "pass"
    if passed:
        require(index is None and len(rows) == len(steps), "incomplete success")
    elif index is None:
        require(code in GLOBAL, "unknown global failure")
    else:
        integer(index, 0, len(steps)-1)
        require(code in FAILURES and len(rows) == index+1, "wrong failing operation")
    if data["image"] is not None:
        require(code not in GLOBAL, "unexpected screenshot")
        validate_image(data["image"], view)
    events = []
    for i, row in enumerate(rows):
        ok = i != index
        observation(row, steps[i], view, ok, not ok and code == "mismatch")
        events.append((f"lab.{slot}.{i}." + row["op"], "verified" if ok else "failed",
                       digest(encode([slot, i, row]))))
    events.append((f"lab.{slot}.result", "verified" if passed else "failed", digest(raw)))
    return data, events


def events_for(raw, anchor, start, policy, schemas, algorithm):
    rows = fmt.ledger(raw, anchor, start, policy, schemas, algorithm=algorithm)
    for line in raw[:-1].split(b"\n"):
        env = compact(line, "alg public_key body signature")
        compact(binary(env["body"]), BODY)
    before = start
    events = []
    for op, status, pre, post in rows:
        require(pre == before, "disconnected predecessor")
        before = post
        events.append((op, status, post))
    return events


def replay(raw, pin, schemas, algorithm, blocks, passed):
    events = events_for(raw, pin["anchor"], pin["plan_hash"], pin["policy"], schemas, algorithm)
    require(events[0] == ("lab.review", "prepared", pin["draft_hash"]), "missing draft review")
    left, right = blocks
    require(events[1:-1] in (left + right, right + left), "invalid test order or readback")
    end = digest(encode([passed, [left[-1][2], right[-1][2]]]))
    require(events[-1] == ("lab.finish", "verified" if passed else "failed", end), "wrong final state")


def recording(folder, pin_path, schemas, algorithm):
    fmt.inventory(folder, FILES)
    pin = fmt.external(pin_path, folder)
    fmt.fields(pin, "anchor plan_hash draft_hash policy")
    for field in ("plan_hash", "draft_hash", "policy"):
        binary(pin[field], 32)
    a = pin["anchor"]
    validate_anchor(a, schemas, algorithm)
    anchor = compact(load(folder/"anchor.json", 4096), browser.ANCHOR_KEYS)
    validate_anchor(anchor, schemas, algorithm)
    require(anchor == a, "external anchor differs")
    manifest = load(folder/"plan.json", 8192)
    raw = load(folder/"draft.json", 1024 * 1024)
    require(digest(manifest) == pin["plan_hash"] and digest(raw) == pin["draft_hash"],
            "plan or draft was changed")
    plan = compact(manifest, "v run draft_hash assets steps_hash parent views policy capture")
    require(plan["v"] == PROFILE and plan["run"] == a["run"] and plan["capture"] is True
            and plan["views"] == browser.VIEWS and plan["draft_hash"] == pin["draft_hash"]
            and plan["policy"] == pin["policy"], "wrong test plan")
    previous = plan["parent"]
    if previous is not None:
        ordered(previous, browser.ANCHOR_KEYS)
        validate_anchor(previous, schemas, algorithm)
        require(a["public_key"] == previous["public_key"]
                and all(a[k] != previous[k] for k in ("run", "nonce", "final_hash")),
                "unrelated signing identity or reused parent run")
    draft = draft_data(raw, plan)
    observations, blocks = [], []
    for slot in range(2):
        data, events = seat(load(folder/f"seat-{slot}.json", 680000), slot, draft["steps"])
        observations.append(data)
        blocks.append(events)
    passed = all(s["code"] == "pass" for s in observations)
    replay(load(folder/"receipts.jsonl", 1024 * 1024), pin, schemas, algorithm, blocks, passed)
    return anchor, plan, draft, observations, passed


def artifact(folder, pin, report, files, count, policy, schemas, algorithm):
    """Verify complete auxiliary chains, keeping generated text and model names private."""
    fmt.inventory(folder, {"anchor.json", "plan.json", "receipts.jsonl"} | set(files))
    anchor = compact(load(folder/"anchor.json", 4096), browser.ANCHOR_KEYS)
    fmt.anchor(anchor, count, schemas, algorithm=algorithm)
    fmt.fields(pin["anchor"], browser.ANCHOR_KEYS)
    fmt.anchor(pin["anchor"], count, schemas, algorithm=algorithm)
    require(anchor == pin["anchor"] and anchor["public_key"] == report["public_key"]
            and all(anchor[k] != report[k] for k in ("run", "nonce", "final_hash")),
            "unrelated or reused signing run")
    raw = load(folder/"plan.json", 65536)
    plan = browser.canonical(raw)
    require(type(plan) is list, "invalid auxiliary plan")
    events = events_for(load(folder/"receipts.jsonl", 1024*1024), anchor, digest(raw), policy, schemas, algorithm)
    return anchor, plan, events


def generation_check(folder, pin_path, anchor, plan, draft, prior, schemas, algorithm):
    pin = fmt.external(pin_path, folder)
    fmt.fields(pin, "anchor draft_hash model")
    repair = plan["parent"] is not None
    a, meta, events = artifact(folder, pin, anchor, ["draft.json"], 3 if repair else 7,
                               GENERATION_POLICY, schemas, algorithm)
    require(len(meta) == 8 and meta[:2] == [GENERATION, a["run"]] and meta[3] == pin["model"]
            and meta[4] == digest(draft["goal"].encode()) and meta[7] == GENERATION_POLICY,
            "unexpected generation plan")
    fmt.text(meta[3], 1024)
    binary(meta[2], 32)
    binary(meta[6], 32)
    require(encode(meta[5]) == encode(plan["parent"]) and pin["draft_hash"] == plan["draft_hash"]
            and load(folder/"draft.json", 1024*1024) == encode(draft), "different generated draft")
    if repair:
        require(prior is not None and all(prior[k] == draft[k] for k in ("html", "css", "steps", "goal"))
                and prior["js"] != draft["js"], "expected a script-only revision")
        orders = [("repair", "repair")]
    else:
        orders = [("planner", "planner", *tail) for tail in (
            ("interface", "interface", "behavior", "behavior"),
            ("interface", "behavior", "interface", "behavior"),
            ("interface", "behavior", "behavior", "interface"))]

    def schedule(order):
        seen = set()
        expected = []
        for role in order:
            if role in seen:
                expected.append(("lab." + role + ".reply", "observed"))
            else:
                expected.append(("lab." + role + ".request", "prepared"))
                seen.add(role)
        return expected
    require([(op, status) for op, status, _ in events[:-1]] in [schedule(order) for order in orders]
            and events[-1] == ("lab.draft", "verified", plan["draft_hash"]), "unexpected draft stages")
    return a


def export_check(folder, pin_path, anchor, plan, draft, schemas, algorithm):
    pin = fmt.external(pin_path, folder)
    fmt.fields(pin, "anchor")
    a, meta, events = artifact(folder, pin, anchor, browser.ASSETS, 5, EXPORT_POLICY, schemas, algorithm)
    expected = [EXPORT, a["run"], anchor, plan["draft_hash"], list(browser.ASSETS), plan["assets"], EXPORT_POLICY]
    require(encode(meta) == encode(expected), "unrelated export")
    rows = [("lab.export", "prepared", anchor["final_hash"])]
    for name, field, commitment in zip(browser.ASSETS, ("html", "css", "js"), plan["assets"], strict=True):
        require(load(folder/name, 49152) == draft[field].encode(), "different exported content")
        if os.name == "nt":
            require(load(folder/(name + ":Zone.Identifier"), 512) == ZONE, "missing local untrusted marker")
        rows.append(("lab.save." + name, "verified", commitment))
    rows.append(("lab.saved", "verified", digest(encode(plan["assets"]))))
    require(rows == events, "unexpected export stages")
    return a


def _verify(folder, pin_path, parent, parent_pin, algorithm, generation, generation_pin, export, export_pin):
    pairs = ((folder, pin_path), (parent, parent_pin), (generation, generation_pin), (export, export_pin))
    dirs, pins = [], []
    for path, pin in pairs:
        require((path is None) == (pin is None), "missing pin or directory")
        if path is not None:
            local = fmt.directory(path)
            require(all(not local.is_relative_to(d) and not d.is_relative_to(local) for d in dirs),
                    "use separate run folders")
            dirs.append(local)
            pins.append(Path(pin).absolute())
    require(all(not p.is_relative_to(d) for p in pins for d in dirs), "use independent pins")
    schemas = work.validators()
    folder = fmt.directory(folder)
    anchor, plan, draft, seats, passed = recording(folder, pin_path, schemas, algorithm)
    repair = False
    source = None
    all_runs = [anchor]
    if parent is not None:
        origin = fmt.directory(parent)
        prior, manifest, source, old, success = recording(origin, parent_pin, schemas, algorithm)
        all_runs.append(prior)
        require(plan["parent"] == prior and not success, "expected the linked failed parent")
        require(source["goal"] == draft["goal"] and source["steps"] == draft["steps"]
                and manifest["assets"] != plan["assets"], "different task or unchanged files")
        repair = passed and any(s["code"] == "mismatch" and
                                s["results"][-1]["op"] in ("text", "value") for s in old)
    if generation is not None:
        all_runs.append(generation_check(fmt.directory(generation), generation_pin, anchor, plan, draft,
                                         source, schemas, algorithm))
    if export is not None:
        require(passed, "failed tests cannot authorize an export")
        all_runs.append(export_check(fmt.directory(export), export_pin, anchor, plan, draft, schemas, algorithm))
    for field in ("run", "nonce", "final_hash"):
        require(len({a[field] for a in all_runs}) == len(all_runs), "repeated run identity")
    return dict(passed=passed, algorithm=algorithm, receipts=anchor["count"],
                codes=[s["code"] for s in seats], screenshots=sum(s["image"] is not None for s in seats),
                parent_referenced=plan["parent"] is not None, parent_checked=parent is not None,
                generation_checked=generation is not None, export_checked=export is not None,
                zone_checked=export is not None and os.name == "nt",
                repair_verified=repair, hardware_attested=False, execution_replayed=False,
                isolation_verified=False, model_authorship_verified=False)


def verify(folder, pin_path, *, parent=None, parent_pin=None, algorithm=work.SOFTWARE,
           generation=None, generation_pin=None, export=None, export_pin=None):
    try:
        return _verify(folder, pin_path, parent, parent_pin, algorithm, generation, generation_pin, export, export_pin)
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError, RecursionError,
            OverflowError, struct.error, zlib.error):
        raise work.Rejected("malformed Project Lab evidence") from None


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder")
    cli.add_argument("pin")
    cli.add_argument("--parent")
    cli.add_argument("--parent-pin")
    cli.add_argument("--generation")
    cli.add_argument("--generation-pin")
    cli.add_argument("--export")
    cli.add_argument("--export-pin")
    work.algorithm_arg(cli)
    args = cli.parse_args()
    try:
        result = verify(args.folder, args.pin, parent=args.parent, parent_pin=args.parent_pin,
                        algorithm=args.algorithm, generation=args.generation, generation_pin=args.generation_pin,
                        export=args.export, export_pin=args.export_pin)
    except work.Rejected:
        sys.exit("Project Lab evidence rejected. Check the reviewed pins and recording integrity.")
    print(json.dumps(result, indent=2))
    return 0 if result["passed"] else 2


if __name__ == "__main__":
    sys.exit(main())
