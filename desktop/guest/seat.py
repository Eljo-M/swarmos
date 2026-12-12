# SPDX-License-Identifier: MIT
"""Single disposable X seat. Input is an inventory of anonymous size/group counts."""
import base64
import hashlib
import io
import json
import os
import pathlib
import subprocess
import sys
import time
from collections import Counter

from PIL import Image
from Xlib import X, XK, display
from Xlib.ext import xtest


def require(ok):
    if not ok:
        raise RuntimeError("Seat assertion failed")


def report(role, rows):
    require(role in ("inventory", "duplicates") and 0 < len(rows) <= 32)
    counts = Counter()
    seen = {}
    repeats = []
    for i, (group, size, ref) in enumerate(rows, 1):
        require(group in ("Documents", "Data", "Images", "Slides", "Duplicates"))
        require(type(size) is int and 0 <= size <= 8388608 and type(ref) is int and 0 <= ref < 32)
        counts[group] += 1
        if ref in seen:
            repeats.append((i, seen[ref], size))
        else:
            seen[ref] = i
    if role == "inventory":
        return ["workspace inventory", "", f"files  {len(rows)}", f"bytes  {sum(v[1] for v in rows)}", "",
                "proposed folders", ""] + [f"{name.lower():16} {count}" for name, count in sorted(counts.items())]
    return ["duplicate review", "", f"unique files  {len(seen)}", f"repeat copies  {len(repeats)}",
            f"repeated bytes  {sum(v[2] for v in repeats)}", "", "all originals retained", ""] + [
                f"file {i} matches file {j}" for i, j, _ in repeats]


def run(role, rows):
    require(not os.path.exists("/mnt/c") and not os.path.exists("/mnt/wslg"))
    require(os.getuid() != 0 and os.listdir("/home") == ["agent"])
    lines = report(role, rows)
    os.environ.update(DISPLAY=":71", TERM="xterm", XKB_CONFIG_ROOT="/usr/share/X11/xkb")
    server = subprocess.Popen(["Xvfb", ":71", "-screen", "0", "648x360x24", "-nolisten", "tcp",
                               "-noreset"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    editor = None
    try:
        for _ in range(100):
            if os.path.exists("/tmp/.X11-unix/X71"):
                break
            time.sleep(.025)
        require(server.poll() is None)
        d = display.Display()
        root = d.screen().root
        editor = subprocess.Popen(["xterm", "-geometry", "72x24+0+0", "-b", "0", "-bw", "0",
                                   "-fn", "9x15", "-bg", "#101821", "-fg", "#deebf4",
                                   "-title", role, "-e", "/usr/bin/nano", "-I", "-m", "report.txt"],
                                  stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
        for _ in range(160):
            targets = [w for w in root.query_tree().children if w.get_wm_name() == role
                       and w.get_attributes().map_state == X.IsViewable]
            if len(targets) == 1:
                break
            time.sleep(.025)
        require(len(targets) == 1)
        window = targets[0]
        window.set_input_focus(X.RevertToParent, X.CurrentTime)
        d.sync()

        def key(symbol, ctrl=False):
            require(d.get_input_focus().focus.id == window.id and editor.poll() is None)
            code = d.keysym_to_keycode(XK.string_to_keysym(symbol))
            require(code > 0)
            modifier = d.keysym_to_keycode(XK.XK_Control_L)
            if ctrl:
                xtest.fake_input(d, X.KeyPress, modifier)
            xtest.fake_input(d, X.KeyPress, code)
            xtest.fake_input(d, X.KeyRelease, code)
            if ctrl:
                xtest.fake_input(d, X.KeyRelease, modifier)
            d.sync()

        def frame(op, keys="", result=None):
            d.sync()
            pos = root.query_pointer()
            data = root.get_image(0, 0, 648, 360, X.ZPixmap, 0xffffffff).data
            image = Image.frombytes("RGB", (648, 360), data, "raw", "BGRX")
            out = io.BytesIO()
            image.save(out, "PNG", compress_level=1)
            raw = out.getvalue()
            print(json.dumps(dict(op=op, keys=keys, us=time.monotonic_ns() // 1000, x=pos.root_x, y=pos.root_y,
                                  surface=window.id, digest=hashlib.sha256(raw).hexdigest(),
                                  png=base64.b64encode(raw).decode(), result=result)), flush=True)

        time.sleep(.14)
        frame("focus")
        xtest.fake_input(d, X.MotionNotify, x=4, y=37)
        d.sync()
        pos = root.query_pointer()
        require((pos.root_x, pos.root_y) == (4, 37))
        xtest.fake_input(d, X.ButtonPress, 1)
        xtest.fake_input(d, X.ButtonRelease, 1)
        d.sync()
        frame("click")
        if lines[-1] == "":
            lines.pop()
        for index, line in enumerate(lines):
            for char in line:
                key("space" if char == " " else char)
            newline = index + 1 < len(lines)
            if newline:
                key("Return")
            time.sleep(.018)
            frame("type", line + ("\n" if newline else ""))
        key("o", True)
        time.sleep(.04)
        frame("write", "Ctrl+O")
        key("Return")
        path = pathlib.Path("report.txt")
        expected = "\n".join(lines) + "\n"
        for _ in range(100):
            if path.is_file() and path.read_text() == expected:
                break
            time.sleep(.02)
        require(path.read_text() == expected)
        frame("verified", "Return", expected)
    finally:
        for proc in (editor, server):
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


if __name__ == "__main__":
    run(sys.argv[1], json.loads(sys.argv[2]))
