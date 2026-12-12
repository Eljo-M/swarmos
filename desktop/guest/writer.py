# SPDX-License-Identifier: MIT
"""Isolated notes editor. Standard input contains only the text to insert."""
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import tkinter as tk

from PIL import Image
from Xlib import X, display
from Xlib.ext import xtest


def require(ok):
    if not ok:
        raise RuntimeError("Editor assertion failed")


def edit(role, text):
    require(role in ("writer", "reviewer", "agent1", "agent2", "agent3", "agent4") and 0 < len(text.encode()) <= 16000)
    require(not os.path.exists("/mnt/c") and not os.path.exists("/mnt/wslg"))
    require(os.getuid() != 0 and os.listdir("/home") == ["agent"])
    os.environ.update(DISPLAY=":71", XKB_CONFIG_ROOT="/usr/share/X11/xkb")
    server = subprocess.Popen(["Xvfb", ":71", "-screen", "0", "648x360x24", "-nolisten", "tcp",
                               "-noreset"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    try:
        for _ in range(100):
            if os.path.exists("/tmp/.X11-unix/X71"):
                break
            time.sleep(.025)
        d = display.Display()
        root = d.screen().root
        doc = Path("report.txt")
        app = tk.Tk()
        app.geometry("648x360+0+0")
        app.configure(bg="#191e26")
        accent = "#81e8cc" if role in ("writer", "agent1", "agent3") else "#b9acff"
        title = tk.StringVar(value=role.title() + "    /    Unsaved note")
        tk.Label(app, textvariable=title, bg="#191e26", fg=accent,
                 font=("DejaVu Sans", 11, "bold")).place(x=16, y=12)
        box = tk.Text(app, bg="#101318", fg="#f0f2f6", insertbackground=accent, wrap="word",
                      font=("DejaVu Sans", 12), padx=18, pady=14, spacing2=4, spacing3=5,
                      highlightthickness=0, borderwidth=0)
        box.place(x=0, y=48, width=648, height=312)

        def save():
            with doc.open("xb") as out:
                out.write(box.get("1.0", "end").encode())
            title.set(role.title() + "    /    report.txt    ·    Saved")

        button = tk.Button(app, text="Save", command=save, bg=accent, fg="#101318",
                           relief="flat", borderwidth=0, highlightthickness=0)
        button.place(x=552, y=9, width=80, height=30)
        app.update()
        app.focus_force()
        app.update()

        def frame(op, keys="", result=None):
            app.update()
            d.sync()
            pos = root.query_pointer()
            data = root.get_image(0, 0, 648, 360, X.ZPixmap, 0xffffffff).data
            image = Image.frombytes("RGB", (648, 360), data, "raw", "BGRX")
            out = io.BytesIO()
            image.save(out, "PNG", compress_level=2)
            raw = out.getvalue()
            print(json.dumps(dict(op=op, keys=keys, us=time.monotonic_ns() // 1000, x=pos.root_x,
                                  y=pos.root_y, surface=app.winfo_id(), digest=hashlib.sha256(raw).hexdigest(),
                                  png=base64.b64encode(raw).decode(), result=result)), flush=True)

        def click(x, y):
            for event, args in [(X.MotionNotify, dict(x=x, y=y)), (X.ButtonPress, dict(detail=1)),
                                (X.ButtonRelease, dict(detail=1))]:
                xtest.fake_input(d, event, **args)
                d.sync()
                app.update()
            pos = root.query_pointer()
            require((pos.root_x, pos.root_y) == (x, y))

        require(app.focus_get() == app)
        frame("focus")
        click(21, 68)
        require(app.focus_get() == box)
        frame("click")
        # Tk inserts text as data, including quotes, substitutions and Unicode.
        seed = hashlib.sha256((role + text).encode()).digest()
        minimum = max(6, (len(text) + 19) // 20)
        i = 0
        burst = 0
        while i < len(text):
            width = minimum + seed[burst] % 14
            part = text[i:i + width]
            box.insert("end", part)
            box.mark_set("insert", "end-1c")
            box.see("insert")
            app.update()
            require(box.get("1.0", "end-1c") == text[:i + width])
            caret = box.bbox("insert")
            require(caret is not None)
            x = box.winfo_rootx() + caret[0]
            y = box.winfo_rooty() + caret[1] + caret[3] // 2
            require(0 <= x < 648 and 0 <= y < 360)
            xtest.fake_input(d, X.MotionNotify, x=x, y=y)
            d.sync()
            frame("type", part)
            time.sleep((46 + seed[burst] % 103) / 1000)
            burst += 1
            i += width
        click(592, 24)
        require(doc.exists())
        frame("write")
        result = doc.read_bytes().decode()
        require(result == text + "\n")
        frame("verified", result=result)
        app.destroy()
        d.close()
    finally:
        server.terminate()
        server.wait(timeout=2)


if __name__ == "__main__":
    edit(sys.argv[1], sys.stdin.buffer.read(16001).decode())
