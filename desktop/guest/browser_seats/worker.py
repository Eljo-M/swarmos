# SPDX-License-Identifier: MIT
"""A fixed, offline browser worker. Its only input is a pinned local document."""
import base64
import hashlib
import json
import os
from pathlib import Path
import resource
import signal
import socket
import sys
import time


def check(ok):
    if not ok:
        raise RuntimeError("Browser check failed")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def send(**items):
    print(json.dumps(items, separators=(",", ":")), flush=True)


def guard():
    check(os.getuid() == 1000 and socket.if_nameindex() == [(1, "lo")])
    check(os.statvfs("/").f_flag & os.ST_RDONLY)
    for p in ("/bin/sh", "/bin/bash", "/usr/bin/node", "/usr/bin/xterm", "/usr/bin/xdg-open",
              "/mnt", "/run/WSL", "/run/dbus", "/etc/resolv.conf", "/etc/passwd",
              "/proc/sys/fs/binfmt_misc/WSLInterop", "/dev/input", "/dev/dri", "/dev/dxg"):
        check(not os.path.exists(p))
    flags = dict(line.split(":", 1) for line in Path("/proc/self/status").read_text().splitlines() if ":" in line)
    check(int(flags["NoNewPrivs"]) == 1 and int(flags["CapEff"], 16) == 0)
    check(not any(os.getenv(k) for k in ("WSL_INTEROP", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER")))
    check(not Path("/home/agent/profile").exists())
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (32 << 20, 32 << 20))


def snapshot(page, phase, begin, **extra):
    png = page.screenshot(type="png")
    check(0 < len(png) <= 1024 * 1024)
    send(phase=dict(stage=phase, **extra), us=(time.monotonic_ns()-begin)//1000, hash=digest(png),
         png=base64.b64encode(png).decode("ascii"))


def audit(ctx, slot):
    page = ctx.pages[0]
    ctx.set_default_timeout(3500)
    page.goto("chrome://sandbox/", wait_until="commit", timeout=5000)
    page.wait_for_function("document.body.innerText.length > 40", timeout=5000)
    info = page.locator("body").inner_text()
    check(all(v in info for v in ("Layer 1 Sandbox\tNamespace", "PID namespaces\tYes", "Network namespaces\tYes",
          "Seccomp-BPF sandbox\tYes", "Seccomp-BPF sandbox supports TSYNC\tYes", "You are adequately sandboxed.")))
    check(ctx.browser.version == "159.0.8154.58")
    client = ctx.new_cdp_session(page)
    client.send("Browser.setDownloadBehavior", {"behavior": "deny"})
    ns = [int(os.stat("/proc/self/ns/"+n).st_ino) for n in ("mnt", "pid", "net", "user", "ipc")]
    send(ready=True, ns=ns)
    payload = sys.stdin.buffer.readline(524289)
    check(len(payload) <= 524288 and payload.endswith(b"\n"))
    assets = json.loads(payload)
    studio = len(assets) == 3
    check(studio or len(assets) == 1)
    paths = ("index.html", "style.css", "app.js")
    kinds = ("document", "stylesheet", "script")
    types = ("text/html", "text/css", "text/javascript")
    data = [base64.b64decode(raw, validate=True) for raw in assets]
    check(all(0 < len(raw) <= 262144 for raw in data))
    if studio:
        # These pins come exclusively from the desktop's embedded Studio
        # template. Rust also reconstructs and compares the entire JS file.
        check(digest(data[0]) == "STUDIO_INDEX" and digest(data[1]) == "STUDIO_CSS")
        prefix, js = data[2].split(b"\n", 1)
        check(digest(js) == "STUDIO_JS" and prefix.startswith(b"const tray = Object.freeze(") and prefix.endswith(b")"))
        settings = json.loads(prefix[len(b"const tray = Object.freeze("):-1])
        check(set(settings) == {"title", "width", "depth", "height", "radius"})
    else:
        check(b"<script" not in data[0].lower())
    base = "https://preview.invalid/"
    allowed = {base+paths[i]: i for i in range(len(data))}
    seen = set()
    errors = []
    csp = "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; "
    csp += "script-src 'self'; style-src 'self'" if studio else "script-src 'none'; style-src 'unsafe-inline'"

    def intercept(route):
        req = route.request
        index = allowed.get(req.url)
        if (index is None or req.method != "GET" or index in seen or req.resource_type != kinds[index]
                or req.post_data is not None or req.frame != page.main_frame):
            errors.append(True)
            route.abort()
            return
        seen.add(index)
        route.fulfill(status=200, body=data[index], headers={"Content-Type": types[index]+"; charset=utf-8",
             "Cache-Control":"no-store", "Content-Security-Policy": csp, "X-Content-Type-Options": "nosniff"})

    ctx.route("**/*", intercept)
    for ev in ("download", "popup", "pageerror", "websocket", "dialog"):
        page.on(ev, lambda *_: errors.append(True))
    start = time.monotonic_ns()
    page.goto(base+"index.html")
    page.bring_to_front()
    check(page.evaluate("document.hasFocus() && localStorage.length===0"))
    check(not errors and len(seen) == len(data))
    check(page.locator("h1").count() == 1 and page.locator("h1").is_visible())
    check(page.locator("a,iframe,object,embed,video,audio,link:not([rel=stylesheet])").count()==0)
    check(page.locator("script").count() == int(studio))
    check(page.locator("input").count() == (4 if studio else 0))
    # The listener only observes trusted DOM events. It never synthesizes them.
    page.evaluate("""() => {
       window.__observed=[];
       document.addEventListener('click', e => {
          window.__observed.push([e.clientX,e.clientY,e.isTrusted,document.hasFocus()]);
       },true)
    }""")
    title = page.title()
    check(0 < len(title) <= 240)
    width, height = page.viewport_size["width"], page.viewport_size["height"]
    snapshot(page, "loaded", start, title=title)
    check(sys.stdin.buffer.readline(32) == b"go\n")
    active = time.monotonic_ns()
    if studio:
        target = "width" if slot == 0 else "depth"
        field = page.locator("#"+target)
        field.click()
        check(page.evaluate("document.activeElement.id") == target)
    else:
        # Find the ends of the actual document. A static page contains no
        # links, buttons or forms. Do not simulate a submission or navigation.
        blocks = page.locator("article > :is(h1,p,ul,pre,h2)")
        check(blocks.count() >= 2)
        field = blocks.first if slot == 0 else blocks.last
        field.scroll_into_view_if_needed()
        field.click()
    points = page.evaluate("window.__observed")
    check(len(points) == 1 and points[0][2:] == [True,True])
    x,y = points[0][:2]
    check(0 <= x < width and 0 <= y < height)
    snapshot(page, "interaction", start, x=x, y=y)
    baseline = changed = None
    if studio:
        result = page.locator("#count")
        baseline = int(result.inner_text())
        value = "300" if slot == 0 else "220"
        field.press("Control+a")
        field.press_sequentially(value)
        check(field.input_value() == value and field.get_attribute("aria-invalid") == "false")
        changed = int(result.inner_text())
        result.scroll_into_view_if_needed()
        check(result.is_visible() and page.locator("#summary").inner_text().strip())
    else:
        end = blocks.last if slot == 0 else blocks.first
        end.scroll_into_view_if_needed()
        rect = end.bounding_box()
        check(rect and rect["y"] < height and rect["y"]+rect["height"] > 0)
    overflow = page.evaluate("Math.max(0,document.documentElement.scrollWidth-innerWidth)")
    check(0 <= overflow <= 100000 and len(ctx.pages) == 1 and not errors and not ctx.cookies())
    check(page.url == base+"index.html" and page.evaluate("document.hasFocus()"))
    snapshot(page,"checked",start,begin_ns=active,end_ns=time.monotonic_ns(),overflow=overflow,
             baseline=baseline,changed=changed,document_hash=digest(data[0]),assets=len(seen))


signal.alarm(20)
guard()
sys.path.insert(0, "/app/python")
from playwright.sync_api import sync_playwright
slot = int(sys.argv[1])
check(slot in (0,1))
args = ["--remote-debugging-pipe","--user-data-dir=/home/agent/profile","--no-first-run","--no-default-browser-check",
        "--disable-background-networking","--disable-sync","--window-position=0,0","--window-size=1240,944","about:blank"]
with sync_playwright() as api:
    ctx = api.chromium.launch_persistent_context("/home/agent/profile", executable_path="/app/chrome/chrome",
        headless=False, ignore_default_args=True, chromium_sandbox=True, accept_downloads=False,
        service_workers="block",args=args,timeout=10000,viewport=({"width":1100,"height":720},{"width":390,"height":780})[slot])
    try:
        audit(ctx, slot)
    finally:
        ctx.close()
