# SPDX-License-Identifier: MIT
"""Opt-in guest integration proof. Synthetic files only, no installed model."""
import base64
import concurrent.futures
import ctypes
import hashlib
import json
import os
from pathlib import Path
import secrets
import struct
import subprocess
import sys
import unittest

HERE = Path(__file__).resolve().parent
SEAT = HERE.parent / "browser_seats"
LIMITS = ("NoNewPrivileges=yes", "MemoryMax=896M", "MemorySwapMax=0", "CPUQuota=100%",
          "TasksMax=384", "RuntimeMaxSec=25", "TimeoutStopSec=2", "KillMode=control-group",
          "PrivateNetwork=yes", "PrivateTmp=yes")
HTML = """<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Line total</title>
<link rel="stylesheet" href="style.css"><script src="app.js" defer></script></head>
<body><h1>Line total</h1><input id="quantity" type="number" value="1">
<button id="calculate">Calculate</button><p id="total">Pending</p></body></html>"""
CSS = "body{font:18px sans-serif;margin:24px}input{max-width:110px}p{color:teal}"
JS = """document.getElementById('calculate').addEventListener('click', () => {
 const units=Number(document.getElementById('quantity').value);
 document.getElementById('total').textContent=String(units * 3);
});"""
STEPS = [
    dict(op="fill", id="quantity", text="7"),
    dict(op="value", id="quantity", text="7"),
    dict(op="click", id="calculate", text=""),
    dict(op="text", id="total", text="21"),
]
LIVE = "--wsl" in sys.argv


def payload(script, capture=True, html=HTML):
    assets = [base64.b64encode(data.encode()).decode() for data in (html, CSS, script)]
    return dict(assets=assets, steps=STEPS, capture=capture)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def windows():
    system = ctypes.create_unicode_buffer(512)
    n = ctypes.windll.kernel32.GetSystemDirectoryW(system, len(system))
    if sys.platform != "win32" or not 0 < n < len(system):
        raise RuntimeError("Windows required")
    return [str(Path(system.value) / "wsl.exe"), "-d", "SwarmOS-L2", "-u", "swarm", "--cd", "/tmp", "--exec"]


def check_guest(request):
    control = (SEAT / "controller.py").read_text(encoding="utf8")
    control = control.replace("XPOLICY", json.dumps((SEAT / "x11.txt").read_text(encoding="utf8")))
    control = control.replace("BROWSER_CODE", json.dumps((HERE / "worker.py").read_text(encoding="utf8")))
    args = windows() + ["/usr/bin/systemd-run", "--user", "--quiet", "--wait", "--pipe",
                       "--collect", "--service-type=exec"]
    for limit in LIMITS:
        args.extend(["-p", limit])
    env = dict(os.environ)
    env.pop("WSLENV", None)
    options = dict(env=env, creationflags=subprocess.CREATE_NO_WINDOW)
    tasks = []
    try:
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            try:
                for slot in range(2):
                    unit = "swarmos-project-test-" + secrets.token_hex(16) + ".service"
                    cmd = args + ["--unit=" + unit, "/usr/bin/python3", "-I", "-B", "-S", "-c", control, str(slot)]
                    proc = subprocess.Popen(cmd, **options, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL)
                    tasks.append((proc, unit))
                handshake = [pool.submit(proc.stdout.readline, 4096) for proc, _ in tasks]
                ready = [json.loads(f.result(timeout=25)) for f in handshake]
                for seat in ready:
                    if seat.get("ready") is not True or len(seat["ns"]) != 5 or min(seat["ns"]) <= 0:
                        raise RuntimeError("No browser isolation")
                if any(a == b for a, b in zip(ready[0]["ns"], ready[1]["ns"])):
                    raise RuntimeError("Namespace collision")
                line = json.dumps(request, separators=(",", ":")).encode() + b"\n"

                def execute(proc):
                    proc.stdin.write(line)
                    proc.stdin.close()
                    result = proc.stdout.readline(2_000_000)
                    marker = proc.stdout.readline(64)
                    if (marker != b"swarmos-browser-exit-ok\n" or proc.stdout.read(1) or
                            proc.wait(timeout=28) != 0):
                        raise RuntimeError("Controller did not verify shutdown")
                    return json.loads(result)

                checks = [pool.submit(execute, proc) for proc, _ in tasks]
                return [f.result(timeout=29) for f in checks]
            finally:
                for proc, unit in tasks:
                    if proc.poll() is None:
                        subprocess.run(windows() + ["/usr/bin/systemctl", "--user", "stop", "--no-block", unit],
                                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                       stderr=subprocess.DEVNULL, timeout=4, **options)
                        proc.wait(timeout=6)
    finally:
        for proc, _ in tasks:
            proc.stdin.close()
            proc.stdout.close()


class ProjectTests(unittest.TestCase):
    def test_input_contract(self):
        import runpy
        parse = runpy.run_path(str(HERE / "worker.py"))["parse"]
        req = payload(JS)

        def line(value):
            return json.dumps(value).encode() + b"\n"

        self.assertEqual(parse(line(req))[0][2].decode(), JS)
        for invalid in [
            {**req, "steps": []}, {**req, "steps": [STEPS[2]]},
            {**req, "steps": STEPS * 3}, {**req, "capture": 1},
            {**req, "steps": [{**STEPS[3], "id": "a[id]"}]},
            {**req, "steps": [{**STEPS[3], "text": "x"*257}]},
            {**req, "steps": [{**STEPS[3], "op": "exec"}]},
            {**req, "path": "index.html"}, payload("x"*49153)
        ]:
            with self.assertRaises(RuntimeError):
                parse(line(invalid))

    @unittest.skipUnless(LIVE, "requires explicit --wsl")
    def test_repair(self):
        for js, expected in ((JS.replace("* 3", "+ 3"), "mismatch"), (JS, "pass")):
            req = payload(js)
            for slot, result in enumerate(check_guest(req)):
                print("slot", slot, result["code"], "step", result["step"], "ms", result["elapsed_ms"],
                      "rows", len(result["results"]), "png", bool(result["image"]), flush=True)
                self.assertEqual(result["code"], expected)
                self.assertIs(result["ok"], expected == "pass")
                self.assertEqual(result["step"], None if expected == "pass" else 3)
                self.assertEqual(result["assets"], [sha(base64.b64decode(a)) for a in req["assets"]])
                w, h = ((1100, 720), (390, 780))[slot]
                png = base64.b64decode(result["image"], validate=True)
                self.assertLessEqual(len(png), 480*1024)
                self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
                self.assertEqual(struct.unpack(">II", png[16:24]), (w, h))
                previous = 0
                self.assertEqual(len(result["replay"]), len(STEPS))
                for row, event in zip(result["results"], result["replay"], strict=True):
                    self.assertEqual(set(event), {"elapsed_ms", "point", "image"})
                    self.assertTrue(previous <= event["elapsed_ms"] <= result["elapsed_ms"])
                    previous = event["elapsed_ms"]
                    data = base64.b64decode(event["image"], validate=True)
                    self.assertLessEqual(len(data), 96*1024)
                    self.assertEqual(struct.unpack(">II", data[16:24]), (w, h))
                    if row["op"] == "click":
                        x, y, width, height = row["box"]
                        self.assertIsNotNone(event["point"])
                        cx, cy = event["point"]
                        self.assertTrue(x <= cx < x+width and y <= cy < y+height)
                    else:
                        self.assertIsNone(event["point"])
                self.assertNotEqual(result["replay"][0]["image"], result["replay"][1]["image"])
                self.assertNotEqual(result["replay"][2]["image"], result["replay"][3]["image"])
                for row, spec in zip(result["results"], STEPS, strict=True):
                    self.assertEqual((row["op"], row["id"]), (spec["op"], spec["id"]))
                    x, y, width, height = row["box"]
                    self.assertTrue(0 <= x < x+width <= w and 0 <= y < y+height <= h)
                    value = "10" if spec["id"] == "total" and expected == "mismatch" else spec["text"]
                    self.assertEqual(row["actual_hash"], sha(value.encode()) if value else None)
                    self.assertEqual(row["ok"], value == spec["text"])

    @unittest.skipUnless(LIVE, "requires explicit --wsl")
    def test_observed_click(self):
        # Page-world overrides and a fake click cannot supply the observed position.
        script = JS + """
        const real = document.getElementById("calculate");
        Object.defineProperty(MouseEvent.prototype, "clientX", { get(){return 0} });
        window.addEventListener('pointerdown', () => real.dispatchEvent(new MouseEvent('click', {
          clientX: 1, clientY: 1, detail: 1, bubbles: true
        })), {once: true});
        """
        for result in check_guest(payload(script)):
            self.assertTrue(result["ok"])
            self.assertGreater(result["replay"][2]["point"][0], 1)
        # An operation that violates page policy invalidates all earlier captures.
        script = JS + "\ndocument.getElementById('calculate').onclick=()=>alert('denied');"
        for result in check_guest(payload(script)):
            self.assertEqual(result["code"], "blocked")
            self.assertIsNone(result["image"])
            self.assertEqual(result["replay"], [])

    @unittest.skipUnless(LIVE, "requires explicit --wsl")
    def test_denials(self):
        for name, req, expected in (
            ("dialog", payload(JS + "\nalert('UNTRUSTED_DIAGNOSTIC')", False), "blocked"),
            ("fetch", payload(JS + "\nfetch('/forbidden').catch(()=>{})", False), "blocked"),
            ("eval", payload(JS + "\ntry { eval('0') } catch {}", False), "blocked"),
            ("inline", payload(JS, False, HTML.replace("<h1>", "<script>void 0</script><h1>")), "blocked"),
            ("exception", payload(JS + "\nthrow Error('UNTRUSTED_DIAGNOSTIC')", False), "script"),
            ("missing", payload(JS.replace("'total'", "'other'"), False,
                                HTML.replace('id="total"', 'id="other"')), "missing"),
            ("duplicate", payload(JS, False, HTML.replace("<h1>", '<h1 id="total">')), "ambiguous"),
            ("hidden", payload(JS, False, HTML.replace('<p id="total"', '<p hidden id="total"')), "hidden"),
            ("disabled", payload(JS, False, HTML.replace("<button ", "<button disabled ")), "unsupported"),
            ("replaced", payload(JS + "\nconst q=document.getElementById('quantity');"
                                 "q.oninput=()=>q.replaceWith(q.cloneNode(true));", False), "unsupported"),
        ):
            with self.subTest(name=name):
                for result in check_guest(req):
                    self.assertFalse(result["ok"])
                    self.assertEqual(result["code"], expected)
                    self.assertIsNone(result["image"])
                    self.assertEqual(result["replay"], [])
                    self.assertNotIn("UNTRUSTED_DIAGNOSTIC", json.dumps(result))


if __name__ == "__main__":
    unittest.main(argv=[a for a in sys.argv if a != "--wsl"])
