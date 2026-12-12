# SPDX-License-Identifier: MIT
"""Synthetic offline Lab proofs. Ephemeral software keys, including the P-256 fixtures."""
import base64
import json
import os
from pathlib import Path
from random import Random
import struct
from tempfile import TemporaryDirectory
import unittest
import zlib

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

if __package__:
    from . import check_lab as lab
    from .test_check_browser import image
    from .test_check_research import chain, encode, h
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    import check_lab as lab
    from test_check_browser import image
    from test_check_research import chain, encode, h
    from test_check_signatures import SoftwareP256, PLATFORM

POLICY = b"synthetic lab policy"
VIEWS = [[1100, 720], [390, 780]]


def large_image():
    # A structurally valid PNG above the replay budget but within the final screenshot budget.
    w, d = VIEWS[0]
    rng = Random(200)
    pixels = b"".join(b"\0" + rng.randbytes(3*w) for _ in range(32)) + bytes((1+3*w)*(d-32))
    data = zlib.compress(pixels)
    return (image(0, 1)[:33] + struct.pack(">I", len(data)) + b"IDAT" + data
            + struct.pack(">I", zlib.crc32(b"IDAT" + data)) + image(0, 1)[-12:])


def add_samples(data, mode):
    samples = data["replay"] = []
    if data["code"] in lab.GLOBAL and mode != "forbidden_frame":
        return
    for i, row in enumerate(data["results"]):
        point = None
        if row["op"] == "click" and row["ok"] and mode != "null_click":
            point = [123, 95] if data["slot"] == 0 else [4, 72]
        frame = base64.b64encode(image(data["slot"], i)).decode() if row["box"] else None
        samples.append(dict(elapsed_ms=[0, 50, 50, 275][i], point=point, image=frame))
    if data["slot"] != 0:
        return
    if mode == "one_legacy":
        del data["replay"]
    elif mode == "out_of_order":
        samples[2]["elapsed_ms"] = 49
    elif mode == "past_end":
        samples[-1]["elapsed_ms"] += 1
    elif mode == "time_bool":
        samples[0]["elapsed_ms"] = False
    elif mode == "duplicate_step":
        samples.append(samples[-1])
    elif mode == "no_last":
        samples.pop()
    elif mode == "unexpected_point":
        samples[0]["point"] = [4, 12]
    elif mode == "false_coord":
        samples[2]["point"] = [False, 72]
    elif mode == "extra_coord":
        samples[2]["point"].append(7)
    elif mode == "outside_x":
        samples[2]["point"] = [124, 72]
    elif mode == "outside_y":
        samples[2]["point"] = [4, 96]
    elif mode == "before_x":
        samples[2]["point"] = [3, 72]
    elif mode == "unlocated":
        samples[-1]["image"] = samples[0]["image"]
    elif mode == "wrong_view":
        samples[1]["image"] = base64.b64encode(image(1, 1)).decode()
    elif mode == "bad_frame":
        samples[1]["image"] += "\n"
    elif mode == "oversize_frame":
        samples[1]["image"] = base64.b64encode(large_image()).decode()
    elif mode == "field_order":
        samples[1] = dict(reversed(samples[1].items()))
    elif mode == "extra":
        samples[1]["action"] = "click"
    elif mode == "bad_type":
        data["replay"] = None
    elif mode == "failed_click":
        samples[2]["point"] = [4, 72]


def fixture(root, key, *, parent=None, outcome="pass", mode="", reverse=False, replay=False):
    run = ("b" if parent else "a") * 32
    folder, pin = root / run, root / (run + ".json")
    folder.mkdir()
    changed = bool(parent) and mode != "unchanged"
    steps = [
        dict(op="fill", id="quantity", text="7"),
        dict(op="value", id="quantity", text="7"),
        dict(op="click", id="recalc", text=""),
        dict(op="text", id="line-total", text="21 €"),
    ]
    draft = dict(goal="Calculate row cost", html="<html lang='de'></html>",
                 css="p{color:teal}", js="total = units " + ("*" if changed else "+") + " 3;", steps=steps)
    if mode == "repair_trace":
        draft["js"] += "\n"
    if mode == "large_context":
        draft["html"] += " " * 8300
    if mode == "passive":
        steps[:] = [steps[-1]]
    if mode == "different_goal":
        draft["goal"] = "Another task"
    if mode == "different_tests":
        steps[3]["text"] = "42 €"
    if mode == "style_edit":
        draft["css"] = "p{color:black}"
    if mode == "short_goal":
        draft["goal"] = " a "
    if mode == "selector":
        steps[0]["id"] = "a[href]"
    if mode == "click_text":
        steps[2]["text"] = "unapproved"
    if mode == "no_checks":
        steps[:] = [steps[2]]
    if mode == "oversize":
        draft["js"] = "☂" * 16385
    if mode == "nul":
        draft["html"] += "\0"
    if mode == "bidi":
        steps[3]["text"] += "\u202e"
    if mode == "empty":
        draft["css"] = "\n"
    if mode == "step_order":
        steps[2] = dict(reversed(steps[2].items()))
    raw = encode(draft) + (b"\n" if mode == "draft_whitespace" else b"")
    assets = [h(draft[name].encode()) for name in ("html", "css", "js")]
    if mode == "asset":
        assets.reverse()
    policy = b"another signed policy" if mode == "shift_policy" else POLICY
    plan = dict(v="swarmos.lab.test.v1", run=run, draft_hash=h(raw), assets=assets, steps_hash=h(encode(steps)),
                parent=parent, views=VIEWS, policy=h(policy), capture=True)
    if mode == "plan_order":
        plan = dict(reversed(plan.items()))
    if mode == "steps_hash":
        plan["steps_hash"] = h(b"other")
    if mode == "capture":
        plan["capture"] = 1
    if mode == "fake_parent":
        plan["parent"] = {**parent, "final_hash": h(b"different")}
    manifest = encode(plan)
    (folder/"draft.json").write_bytes(raw)
    (folder/"plan.json").write_bytes(manifest)
    blocks, hashes = [], []
    for slot, (width, height) in enumerate(VIEWS):
        code = outcome if slot == 0 else "pass"
        failed = None
        if code == "fill":
            failed, code = 0, "mismatch"
        elif code == "value":
            failed, code = 1, "mismatch"
        elif code == "failed_click":
            failed, code = 2, "unsupported"
        elif code in ("mismatch", "hidden", "missing", "ambiguous", "unsupported"):
            failed = 3
        rows = []
        for i, spec in enumerate(steps):
            value = None if spec["op"] == "click" else h(spec["text"].encode())
            box = [4, 12+i*30, 120, 24]
            if i == failed:
                value = h("10 €".encode()) if code == "mismatch" else None
                if code != "mismatch" and mode != "failed_click":
                    box = None
            rows.append(dict(op=spec["op"], id=spec["id"], ok=i != failed, actual_hash=value, box=box))
            if i == failed or code in ("script", "timeout", "blocked", "assets"):
                break
        image_slot = 1 - slot if mode == "dimensions" else slot
        png = base64.b64encode(image(image_slot, 1)).decode()
        if mode == "bad_png":
            png = base64.b64encode(image(slot, 1)[:-1] + b"\0").decode()
        if mode == "bad_b64":
            png += "\n"
        if code in ("script", "timeout", "blocked", "assets") and mode != "forbidden_image":
            png = None
        if mode == "no_images":
            png = None
        data = dict(slot=slot, width=width, height=height, code=code, step=failed, results=rows,
                    elapsed_ms=275, image=png)
        if slot == 0:
            if mode == "slot_type":
                data["slot"] = False
            if mode == "elapsed":
                data["elapsed_ms"] = 25001
            if mode == "extra_field":
                data["untrusted"] = "no"
            if mode == "wrong_readback":
                rows[1]["actual_hash"] = h(b"wrong")
            if mode == "wrong_id":
                rows[2]["id"] = "reset"
            if mode == "wrong_op":
                rows[2]["op"] = "fill"
            if mode == "click_hash":
                rows[2]["actual_hash"] = h(b"click")
            if mode == "missing_box":
                rows[-1]["box"] = None
            if mode == "bad_box":
                rows[-1]["box"] = [width-1, 0, 2, 20]
            if mode == "bool_box":
                rows[-1]["box"][0] = True
            if mode == "failure_equals_expected":
                rows[-1]["actual_hash"] = h(steps[-1]["text"].encode())
            if mode == "forged_status":
                rows[-1]["ok"] = 1
            if mode == "truncated":
                rows.pop()
            if mode == "wrong_index":
                data["step"] = 0
            if mode == "row_order":
                rows[-1] = dict(reversed(rows[-1].items()))
        if replay:
            add_samples(data, mode)
        content = encode(data)
        (folder/f"seat-{slot}.json").write_bytes(content)
        hashes.append(h(content))
        block = [(f"lab.{slot}.{i}." + row["op"], "verified" if row["ok"] else "failed",
                  h(encode([slot, i, row]))) for i, row in enumerate(rows)]
        block.append((f"lab.{slot}.result", "verified" if code == "pass" else "failed", h(content)))
        blocks.append(block)
    passed = outcome == "pass"
    if reverse:
        blocks.reverse()
    events = [("lab.review", "prepared", h(raw))] + blocks[0] + blocks[1]
    events.append(("lab.finish", "verified" if passed else "failed", h(encode([passed, hashes]))))
    if mode == "interleave":
        events[2], events[6] = events[6], events[2]
    if mode == "wrong_post":
        events[1] = (*events[1][:2], h(b"other"))
    if mode == "bad_review":
        events[0] = ("lab.review", "prepared", h(manifest))
    if mode == "bad_finish":
        events[-1] = ("lab.finish", "verified", h(encode([True, hashes[::-1]])))
    if mode == "missing_event":
        events.pop(2)
    if mode == "fake_pass":
        events[-1] = ("lab.finish", "verified", h(encode([True, hashes])))
    if mode == "duplicate_seat":
        events = events[:1] + blocks[0] * 2 + events[-1:]
    state, ledger = h(manifest), []
    for name, status, post in events:
        ledger.append((name, status, state, post))
        state = post
    anchor, signed = chain(key, run, h(manifest), policy, ledger, mode)
    (folder/"receipts.jsonl").write_bytes(signed)
    (folder/"anchor.json").write_bytes(encode(anchor))
    pin.write_text(json.dumps(dict(anchor=anchor, plan_hash=h(manifest), draft_hash=h(raw),
                                   policy=h(policy)), sort_keys=True), encoding="utf8")
    return folder, pin


def adjacent(root, tested, key, kind, mode=""):
    folder, pin = root / kind, root / (kind + ".json")
    folder.mkdir()
    draft = json.loads((tested/"draft.json").read_bytes())
    plan = json.loads((tested/"plan.json").read_bytes())
    test = json.loads((tested/"anchor.json").read_bytes())
    dh = h(encode(draft))
    if kind == "generation":
        run = "c"*32
        policy = b"swarmos.lab.generate.v1/local-gguf/no-tools/code-as-data/no-auto-run/repair-locked-tests"
        meta = ["swarmos.lab.generate.v1", run, h(b"model-id"), "Fixture", h(draft["goal"].encode()),
                plan["parent"], h(b"prompts"), h(policy)]
        if mode == "wrong_goal":
            meta[4] = h(b"different")
        if plan["parent"]:
            roles = ["repair.request", "repair.reply"]
        else:
            roles = ["planner.request", "planner.reply", "interface.request", "behavior.request",
                     "interface.reply", "behavior.reply"]
            if mode == "serial":
                roles[3], roles[4] = roles[4], roles[3]
            if mode == "reverse":
                roles[4], roles[5] = roles[5], roles[4]
            if mode == "bad_schedule":
                roles[1], roles[2] = roles[2], roles[1]
        stages = [("lab." + role, "prepared" if role.endswith("request") else "observed",
                   h(role.encode())) for role in roles]
        if mode in ("trace", "wrong_request", "wrong_reply"):
            origin = root / plan["parent"]["run"]
            prior = json.loads((origin/"draft.json").read_bytes())
            observed = [json.loads((origin/f"seat-{i}.json").read_bytes()) for i in range(2)]
            if mode == "wrong_request":
                observed[0]["step"] = 0
            stages[0] = (*stages[0][:2], lab.repair_request(prior, observed))
            if mode != "wrong_reply":
                stages[1] = (*stages[1][:2], h(draft["js"].strip().encode()))
        stages.append(("lab.draft", "verified", dh if mode != "foreign_draft" else h(b"other")))
        (folder/"draft.json").write_bytes(encode(draft))
        extra = dict(draft_hash=dh, model="Fixture")
    else:
        run = "d"*32
        policy = b"swarmos.lab.export.v1/local-new-only/zone3/no-launch"
        files = ["index.html", "style.css", "app.js"]
        meta = ["swarmos.lab.export.v1", run, test, dh, files, plan["assets"], h(policy)]
        stages = [("lab.export", "prepared", test["final_hash"])]
        for name, field in zip(files, ("html", "css", "js")):
            raw = draft[field].encode()
            (folder/name).write_bytes(raw)
            if os.name == "nt":
                (folder/(name+":Zone.Identifier")).write_bytes(lab.ZONE if mode != "lost_zone" else b"")
            stages.append(("lab.save." + name, "verified", h(raw)))
        stages.append(("lab.saved", "verified", h(encode(plan["assets"]))))
        if mode == "save_order":
            stages[1], stages[2] = stages[2], stages[1]
        if mode == "output":
            (folder/"style.css").write_bytes(b"other")
        if mode == "wrong_test":
            meta[2] = {**test, "run":"e"*32}
        extra = {}
    manifest = encode(meta)
    (folder/"plan.json").write_bytes(manifest)
    state, ledger = h(manifest), []
    for name, status, post in stages:
        ledger.append((name, status, state, post))
        state = post
    a, signed = chain(key, run, h(manifest), policy, ledger, mode)
    (folder/"receipts.jsonl").write_bytes(signed)
    (folder/"anchor.json").write_bytes(encode(a))
    pin.write_bytes(encode(dict(anchor=a, **extra)))
    return {kind: folder, kind + "_pin": pin}


class Lab(unittest.TestCase):
    def test_public_repair_against_fixed_pins(self):
        # Verifies a real captured request against this checker's independent
        # reconstruction. Never run the project or expose the original text.
        f = Path(__file__).resolve().parent / "repair32"
        for name, sha in (
            ("firstTest", "4ec1d32295709de35ace14c7986384f7f8c520bc02343ad318360edf1114850b"),
            ("fixDraft", "2746d642f2715771bacb6adf9db1ba8342dc61e08b5e2d3dfe5306a13054b997"),
            ("fixTest", "9621fa17dc05354d62c15b4e240e1d25f313f1e98aac08eac7b2bf2aa243975c")
        ):
            self.assertEqual(h((f/(name + "Pin.json")).read_bytes()), sha)
        opts = dict(parent=f/"firstTest", parent_pin=f/"firstTestPin.json",
                    generation=f/"fixDraft", generation_pin=f/"fixDraftPin.json",
                    algorithm=PLATFORM, require_repair_trace=True)
        record = lab.verify(f/"fixTest", f/"fixTestPin.json", **opts)
        self.assertEqual(record["receipts"], 20)
        self.assertTrue(record["repair_request_checked"] and record["repair_reply_checked"])
        self.assertFalse(record["model_authorship_verified"] or record["execution_replayed"])
        self.assertFalse(record["replay_present"])
        self.assertEqual(record["replay_samples"], 0)
        with self.assertRaises(lab.work.Rejected):
            lab.verify(f/"fixTest", f/"fixTestPin.json", **opts, require_replay=True)

    def test_repair_trace_with_signed_unrelated_exchange(self):
        for mode in ("trace", "wrong_request", "wrong_reply", "omitted"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                root, key = Path(tmp), Ed25519PrivateKey.generate()
                parent, pin = fixture(root, key, outcome="mismatch", replay=True)
                a = json.loads((parent/"anchor.json").read_bytes())
                current = fixture(root, key, parent=a, mode="repair_trace", replay=True)
                opts = dict(parent=parent, parent_pin=pin)
                if mode != "omitted":
                    opts.update(adjacent(root, current[0], key, "generation", mode))
                result = lab.verify(*current, **opts)
                self.assertEqual(result["repair_request_checked"], mode in ("trace", "wrong_reply"))
                self.assertEqual(result["repair_reply_checked"], mode in ("trace", "wrong_request"))
                self.assertFalse(result["model_authorship_verified"])
                if mode == "trace":
                    self.assertTrue(lab.verify(*current, **opts, require_repair_trace=True)["repair_verified"])
                else:
                    with self.assertRaises(lab.work.Rejected):
                        lab.verify(*current, **opts, require_repair_trace=True)

    def test_replay_frames_and_points_are_observations_only(self):
        for key, profile in ((Ed25519PrivateKey.generate(), lab.work.SOFTWARE), (SoftwareP256(), PLATFORM)):
            for mode in ("ok", "null_click", "script", "blocked", "assets", "timeout", "hidden", "mismatch"):
                with self.subTest(mode=mode, profile=profile), TemporaryDirectory() as tmp:
                    outcome = "pass" if mode in ("ok", "null_click") else mode
                    args = fixture(Path(tmp), key, outcome=outcome, mode=mode, replay=True, reverse=True)
                    record = lab.verify(*args, algorithm=profile, require_replay=True)
                    self.assertTrue(record["replay_present"])
                    count = 4 if mode in lab.GLOBAL else 8
                    self.assertEqual(record["replay_samples"], count)
                    self.assertEqual(record["replay_frames"], count - (mode == "hidden"))
                    self.assertEqual(record["replay_points"], 0 if mode == "null_click" else count // 4)
                    self.assertEqual(record["passed"], outcome == "pass")
                    self.assertFalse(record["execution_replayed"])
                    path = args[0] / "seat-1.json"
                    seat = json.loads(path.read_bytes())
                    seat["replay"][1]["elapsed_ms"] -= 1  # Still plausible, now unsigned.
                    path.write_bytes(encode(seat))
                    with self.assertRaises(lab.work.Rejected):
                        lab.verify(*args, algorithm=profile)

    def test_signed_replay_forgery(self):
        raw = large_image()
        self.assertGreater(len(raw), lab.FRAME_LIMIT)
        lab.validate_image(base64.b64encode(raw).decode(), VIEWS[0])
        cases = ("one_legacy out_of_order past_end time_bool duplicate_step no_last unexpected_point "
                 "false_coord extra_coord outside_x outside_y before_x wrong_view bad_frame oversize_frame "
                 "field_order extra bad_type").split()
        variants = [(mode, "pass") for mode in cases]
        variants.extend([("unlocated", "hidden"), ("failed_click", "failed_click")])
        variants.extend([("forbidden_frame", code) for code in lab.GLOBAL])
        for mode, outcome in variants:
            with self.subTest(mode=mode, outcome=outcome), TemporaryDirectory() as tmp:
                args = fixture(Path(tmp), Ed25519PrivateKey.generate(), mode=mode, outcome=outcome, replay=True)
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*args)

    def test_generation_limits_and_mixed_scopes(self):
        for mode in ("policy", "shift_policy", "passive", "mixed", "large_context", "alias_parent"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                root, key = Path(tmp), Ed25519PrivateKey.generate()
                opts = {}
                if mode in ("policy", "passive"):
                    current = fixture(root, key, mode="passive")
                    self.assertTrue(lab.verify(*current)["passed"])
                    if mode == "policy":
                        opts.update(require_guest_policy=True)
                    else:
                        opts.update(adjacent(root, current[0], key, "generation"))
                else:
                    old, pin = fixture(root, key, outcome="mismatch", mode="large_context" if mode == "large_context" else "")
                    a = json.loads((old/"anchor.json").read_bytes())
                    if mode == "alias_parent":
                        # Omit the parent directory and try to reuse its run in an export.
                        a["run"] = "d"*32
                    else:
                        opts.update(parent=old, parent_pin=pin)
                    current = fixture(root, key, parent=a, mode=mode, replay=mode == "mixed")
                    if mode in ("large_context", "alias_parent"):
                        opts.update(adjacent(root, current[0], key, "generation" if mode == "large_context" else "export"))
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*current, **opts)

    def test_origins_and_export(self):
        for mode in ("serial", "parallel", "reverse", "repair"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                root = Path(tmp)
                key = Ed25519PrivateKey.generate() if mode == "parallel" else SoftwareP256()
                algorithm = lab.work.SOFTWARE if mode == "parallel" else PLATFORM
                previous, opts = None, {}
                if mode == "repair":
                    parent, pp = fixture(root, key, outcome="mismatch")
                    previous = json.loads((parent/"anchor.json").read_bytes())
                    opts.update(parent=parent, parent_pin=pp)
                current = fixture(root, key, parent=previous)
                for kind in ("generation", "export"):
                    opts.update(adjacent(root, current[0], key, kind, mode))
                report = lab.verify(*current, **opts, algorithm=algorithm)
                self.assertTrue(report["generation_checked"] and report["export_checked"])
                self.assertEqual(report["zone_checked"], os.name == "nt")
                self.assertEqual(report["repair_verified"], mode == "repair")
                self.assertFalse(report["model_authorship_verified"])
                self.assertNotIn("Fixture", json.dumps(report))

    def test_unrelated_origin_or_export_denied(self):
        origins = ["style_edit", "foreign_draft", "bad_schedule", "wrong_goal", "merkle", "flow"]
        exports = ["save_order", "output", "wrong_test", "failed", "policy", "tool"]
        if os.name == "nt":
            exports.append("lost_zone")
        for mode in origins + exports:
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                root = Path(tmp)
                key = Ed25519PrivateKey.generate()
                if mode == "style_edit":
                    parent, pp = fixture(root, key, outcome="mismatch")
                    ref = json.loads((parent/"anchor.json").read_bytes())
                    current = fixture(root, key, parent=ref, mode=mode)
                else:
                    current = fixture(root, key, outcome="mismatch" if mode == "failed" else "pass")
                opts = adjacent(root, current[0], key, "generation" if mode in origins else "export", mode)
                if mode == "style_edit":
                    opts.update(parent=parent, parent_pin=pp)
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*current, **opts)

    def test_metadata_requires_native_chunk_shape(self):
        raw = image(0, 1)

        def chunk(name, body):
            return struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name+body))

        def check(extra):
            amended = raw[:33] + extra + raw[33:]
            lab.validate_image(base64.b64encode(amended).decode(), VIEWS[0])

        valid = chunk(b"sRGB", b"\x03") + chunk(b"pHYs", b"\0"*8 + b"\x01")
        check(valid)
        for extra in (valid*2, chunk(b"sRGB", b"\x04"), chunk(b"pHYs", b"\0"*8 + b"\x02"),
                      chunk(b"gAMA", b"bad"), chunk(b"cHRM", b"\0"*33)):
            with self.assertRaises(lab.work.Rejected):
                check(extra)

    def test_both_algorithms_and_arrival_orders(self):
        for key, profile in [(Ed25519PrivateKey.generate(), lab.work.SOFTWARE), (SoftwareP256(), PLATFORM)]:
            for reverse in (False, True):
                with self.subTest(profile=profile, reverse=reverse), TemporaryDirectory() as tmp:
                    args = fixture(Path(tmp), key, reverse=reverse)
                    result = lab.verify(*args, algorithm=profile)
                    self.assertTrue(result["passed"])
                    self.assertEqual(result["receipts"], 12)
                    self.assertEqual(result["screenshots"], 2)
                    self.assertFalse(result["repair_verified"] or result["hardware_attested"])
                    self.assertNotIn("Calculate", json.dumps(result))
                    with self.assertRaises(lab.work.Rejected):
                        lab.verify(*args, algorithm=PLATFORM if profile != PLATFORM else lab.work.SOFTWARE)

    def test_repair_requires_prior_failed_assertion(self):
        for outcome in ("mismatch", "value", "fill", "blocked", "timeout", "script", "assets",
                        "hidden", "missing", "ambiguous", "unsupported"):
            with self.subTest(outcome=outcome), TemporaryDirectory() as tmp:
                key = Ed25519PrivateKey.generate()
                old, pin = fixture(Path(tmp), key, outcome=outcome)
                self.assertFalse(lab.verify(old, pin)["passed"])
                a = json.loads((old/"anchor.json").read_bytes())
                fresh = fixture(Path(tmp), key, parent=a, mode="no_images", reverse=True)
                self.assertFalse(lab.verify(*fresh)["repair_verified"])
                pair = lab.verify(*fresh, parent=old, parent_pin=pin)
                self.assertTrue(pair["passed"] and pair["parent_checked"])
                self.assertEqual(pair["screenshots"], 0)
                self.assertEqual(pair["repair_verified"], outcome in ("mismatch", "value"))
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*fresh, parent=old)

    def test_different_parent_or_task_rejected(self):
        for mode in ("fake_parent", "changed_key", "different_goal", "different_tests", "unchanged",
                     "passing_parent", "parent_tamper"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                key = Ed25519PrivateKey.generate()
                old, pin = fixture(Path(tmp), key, outcome="pass" if mode == "passing_parent" else "mismatch")
                a = json.loads((old/"anchor.json").read_bytes())
                fresh = fixture(Path(tmp), Ed25519PrivateKey.generate() if mode == "changed_key" else key,
                                parent=a, mode=mode)
                if mode == "parent_tamper":
                    (old/"seat-0.json").write_bytes(b"{}")
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*fresh, parent=old, parent_pin=pin)

    def test_semantic_forgery_even_with_valid_signatures(self):
        cases = ("short_goal selector click_text no_checks oversize nul bidi empty step_order draft_whitespace "
                 "asset plan_order steps_hash capture dimensions bad_png bad_b64 slot_type elapsed extra_field "
                 "wrong_readback wrong_id wrong_op click_hash missing_box bad_box bool_box forged_status "
                 "truncated row_order interleave wrong_post bad_review bad_finish missing_event duplicate_seat "
                 "policy merkle tool flow signature_scope rollback previous").split()
        failures = [(mode, "pass") for mode in cases]
        failures += [(mode, "mismatch") for mode in
                     ("failure_equals_expected", "missing_box", "wrong_index", "fake_pass")]
        failures += [("forbidden_image", "script")]
        for mode, outcome in failures:
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                args = fixture(Path(tmp), Ed25519PrivateKey.generate(), mode=mode, outcome=outcome)
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(*args)

    def test_inventory_pin_and_byte_tampering(self):
        for mode in ("extra", "missing", "alias", "duplicate", "signature", "pin", "raw"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                root = Path(tmp)
                folder, pin = fixture(root, Ed25519PrivateKey.generate())
                seat, chain_path = folder/"seat-0.json", folder/"receipts.jsonl"
                if mode == "extra":
                    (folder/"extra").write_bytes(b"")
                elif mode == "missing":
                    seat.unlink()
                elif mode == "alias":
                    (root/"alias").hardlink_to(seat)
                elif mode == "duplicate":
                    seat.write_bytes(b'{"slot":0,' + seat.read_bytes()[1:])
                elif mode == "signature":
                    first, rest = chain_path.read_bytes().split(b"\n", 1)
                    chain_path.write_bytes(encode(dict(json.loads(first), signature="00"*64)) + b"\n" + rest)
                elif mode == "pin":
                    pin.write_bytes(encode(dict(json.loads(pin.read_bytes()), draft_hash=h(b"different"))))
                elif mode == "raw":
                    seat.write_bytes(seat.read_bytes() + b"\n")
                with self.assertRaises(lab.work.Rejected):
                    lab.verify(folder, pin)


if __name__ == "__main__":
    unittest.main()
