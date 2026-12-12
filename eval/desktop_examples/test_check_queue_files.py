# SPDX-License-Identifier: MIT
"""Offline checks of typed Windows readbacks and the published gallery."""
import json
from pathlib import Path
import unittest

if __package__:
    from . import queue_files as files
else:
    import queue_files as files

Rejected = files.core.work.Rejected
digest, encode = files.digest, files.encode


def sample(subject, selected=True):
    display = dict(id=r"\\.\DISPLAY2", x=-1280, y=-80, width=1280,
                   height=720, primary=False, dpi=120)
    events, records = [], [("desktop",)]
    helper = digest(b"fixture")
    policy = digest(encode(["calculator", helper, "approved-once", display]))
    source = subject + "\n" + (display["id"] + "\n" if selected else "")
    plan = digest(encode([policy, digest(source.encode()), None]))
    for i, (name, value) in enumerate(files.calculate(subject)):
        event = dict(slot=0, role="Calculator", action=name, x=-1280+i, y=639,
                     elapsed_ms=70*i, readback_hash=digest(value.encode()))
        events.append(event)
        after = digest(encode(["swarmos.windows.event.v1", "calculator", display, event]))
        status = "verified" if name == "equalButton" else "observed"
        records.append(("windows.0.Calculator."+name, status, None, after))
    history = dict(version=1, mode="calculator", display=display, events=events)
    return [history, records, helper, subject, policy, plan]


class QueueFiles(unittest.TestCase):
    def test_arithmetic(self):
        for text, result in [("0*999999", "0"), ("19+4", "23"), ("0-712", "-712"),
                             ("900-90", "810"), ("999999*999999", "999998000001")]:
            with self.subTest(text=text):
                calls = list(files.calculate(text))
                self.assertEqual(calls[0], ("open", "0"))
                self.assertEqual(calls[-1], ("equalButton", result))
                for selected in (False, True):
                    files.calculator(*sample(text, selected))
        for text in ("01+2", "-1+1", "2+000", "1/2", "1000000*0", "1.2+1", "1+٢", "0+1\n"):
            with self.subTest(text=text), self.assertRaises(Rejected):
                list(files.calculate(text))

    def test_readback_bounds(self):
        for field, value in (("x", -1281), ("x", 0), ("y", -81), ("y", 640),
                             ("elapsed_ms", 69), ("elapsed_ms", 46001), ("elapsed_ms", 140.0),
                             ("slot", False), ("role", "Other"), ("action", "equalButton"),
                             ("readback_hash", digest(b"18")), ("value", 19)):
            with self.subTest(field=field, value=value), self.assertRaises(Rejected):
                args = sample("19+4")
                history, rows = args[:2]
                event = history["events"][2]
                event[field] = value
                # Even a matching event digest must not legalize an invalid readback.
                after = digest(encode(["swarmos.windows.event.v1", "calculator", history["display"], event]))
                rows[3] = (*rows[3][:3], after)
                files.calculator(*args)

    def test_wrong_bindings(self):
        for i, replacement in ((2, digest(b"another helper")), (3, "19-4"),
                               (4, digest(b"fake")), (5, digest(b"wrong"))):
            with self.subTest(index=i), self.assertRaises(Rejected):
                args = sample("19+4")
                args[i] = replacement
                files.calculator(*args)
        for mutate in (lambda h, r: h["display"].update(primary=True),
                       lambda h, r: h["events"][-1].update(x=-5),
                       lambda h, r: h["events"].pop(),
                       lambda h, r: r.reverse(),
                       lambda h, r: r.pop()):
            with self.assertRaises(Rejected):
                args = sample("19+4")
                mutate(*args[:2])
                files.calculator(*args)

    def test_gallery_files(self):
        root = Path(__file__).resolve().parent / "gallery22"
        data = (root/"pin.json").read_bytes()
        self.assertEqual(digest(data), "9ef0d4c200b6c833fc1ce870627b85ae26615cd16a9080dc5806592a4991074c")
        pin = json.loads(data)
        rows = [(None, None, None, pin[name]) for name in ("candidates_hash", "photos_hash")]
        args = [root/"run", pin["anchor"], dict(tool="photos", count=7), "bunnies", rows,
                None, None, pin["plan_hash"]]
        files.check(*args)
        with self.assertRaises(Rejected):
            files.check(*args, algorithm="ES256-TPM-PCP")
        for index, wrong in ((2, dict(tool="photos", count=6)), (3, None), (4, rows[::-1]),
                             (7, digest(b"wrong plan"))):
            with self.subTest(index=index), self.assertRaises(Rejected):
                bad = list(args)
                bad[index] = wrong
                files.check(*bad)
