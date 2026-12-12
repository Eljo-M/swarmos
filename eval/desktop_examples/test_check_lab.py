# SPDX-License-Identifier: MIT
"""Synthetic offline Lab proofs. Ephemeral software keys, including the P-256 fixtures."""
import base64
import json
import os
from pathlib import Path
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


def fixture(root, key, *, parent=None, outcome="pass", mode="", reverse=False):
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
    plan = dict(v="swarmos.lab.test.v1", run=run, draft_hash=h(raw), assets=assets, steps_hash=h(encode(steps)),
                parent=parent, views=VIEWS, policy=h(POLICY), capture=True)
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
        elif code in ("mismatch", "hidden", "missing", "ambiguous", "unsupported"):
            failed = 3
        rows = []
        for i, spec in enumerate(steps):
            value = None if spec["op"] == "click" else h(spec["text"].encode())
            box = [4, 12+i*30, 120, 24]
            if i == failed:
                value = h("10 €".encode()) if code == "mismatch" else None
                if code != "mismatch":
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
    anchor, signed = chain(key, run, h(manifest), POLICY, ledger, mode)
    (folder/"receipts.jsonl").write_bytes(signed)
    (folder/"anchor.json").write_bytes(encode(anchor))
    pin.write_text(json.dumps(dict(anchor=anchor, plan_hash=h(manifest), draft_hash=h(raw),
                                   policy=h(POLICY)), sort_keys=True), encoding="utf8")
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
