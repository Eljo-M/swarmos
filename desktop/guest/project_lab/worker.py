# SPDX-License-Identifier: MIT
"""Build and exercise one reviewed project inside a private browser seat."""
import base64
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import socket
import sys
import time


NAMES = ("index.html", "style.css", "app.js")
TYPES = ("text/html", "text/css", "text/javascript")
KINDS = ("document", "stylesheet", "script")
BASE = "https://project.invalid/"
URLS = tuple(BASE + name for name in NAMES)
SIZES = ({"width": 1100, "height": 720}, {"width": 390, "height": 780})
POLICY = (
    "default-src 'none'; base-uri 'none'; object-src 'none'; "
    "form-action 'none'; frame-ancestors 'none'; sandbox allow-scripts; "
    "script-src https://project.invalid/app.js; style-src https://project.invalid/style.css"
)
FORBIDDEN = (
    "iframe,frame,embed,object,applet,base,form,a[href],area[href],meta[http-equiv],"
    "input:not(:is([type=text i],[type=number i],:not([type]))),"
    "script:not([src]),link:not([rel=stylesheet]),[autofocus],[contenteditable]"
)
INPUTS = "input[type=text i],input[type=number i],input:not([type]),textarea"


def check(ok):
    if not ok:
        raise RuntimeError("Project boundary failed")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def send(**items):
    print(json.dumps(items, separators=(",", ":")), flush=True)


def guard():
    import resource
    check(os.getuid() == 1000 and socket.if_nameindex() == [(1, "lo")])
    check(os.statvfs("/").f_flag & os.ST_RDONLY)
    for name in ("/bin/sh", "/bin/bash", "/usr/bin/node", "/usr/bin/xterm", "/usr/bin/xdg-open",
                 "/mnt", "/run/WSL", "/run/dbus", "/etc/resolv.conf", "/etc/passwd",
                 "/proc/sys/fs/binfmt_misc/WSLInterop", "/dev/input", "/dev/dri", "/dev/dxg"):
        check(not os.path.exists(name))
    flags = dict(line.split(":", 1) for line in Path("/proc/self/status").read_text().splitlines() if ":" in line)
    check(int(flags["NoNewPrivs"]) == 1 and int(flags["CapEff"], 16) == 0)
    check(not any(os.getenv(k) for k in ("WSL_INTEROP", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS",
                                       "PULSE_SERVER", "PLAYWRIGHT_BROWSERS_PATH")))
    check(Path.cwd() == Path("/home/agent") and not Path("profile").exists())
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (32 << 20, 32 << 20))
    os.umask(0o077)


def unique(items):
    data = dict(items)
    check(len(data) == len(items))
    return data


def parse(line):
    check(0 < len(line) <= 262144 and line.endswith(b"\n"))
    obj = json.loads(line.decode("utf-8"), object_pairs_hook=unique)
    check(type(obj) is dict and set(obj) in ({"assets", "steps"}, {"assets", "steps", "capture"}))
    capture = obj.get("capture", False)
    check(type(capture) is bool)
    items = obj["assets"]
    check(type(items) is list and len(items) == 3)
    files = []
    for item in items:
        check(type(item) is str and 0 < len(item) <= 65536)
        raw = base64.b64decode(item, validate=True)
        check(0 < len(raw) <= 49152 and base64.b64encode(raw).decode() == item)
        check("\x00" not in raw.decode("utf-8"))
        files.append(raw)
    steps = obj["steps"]
    check(type(steps) is list and 1 <= len(steps) <= 10)
    for step in steps:
        check(type(step) is dict and set(step) == {"op", "id", "text"})
        check(step["op"] in ("click", "fill", "text", "value"))
        check(type(step["id"]) is str and re.fullmatch("[A-Za-z][A-Za-z0-9_-]{0,63}", step["id"]))
        text = step["text"]
        check(type(text) is str and len(text) <= 256 and b"\0" not in text.encode())
        check(step["op"] != "click" or not text)
    check(any(step["op"] in ("text", "value") for step in steps))
    return files, steps, capture


def build(raw):
    src, dist = Path("source"), Path("dist")
    src.mkdir()
    dist.mkdir()
    built = []
    for name, data in zip(NAMES, raw, strict=True):
        source, target = src / name, dist / name
        with source.open("xb") as out:
            check(out.write(data) == len(data))
        source.chmod(0o400)
        with target.open("xb") as out:
            check(out.write(source.read_bytes()) == len(data))
        target.chmod(0o400)
        check(not source.samefile(target))
        built.append(target.read_bytes())
    check(built == raw)
    src.chmod(0o500)
    dist.chmod(0o500)
    return built


def sandbox(ctx, page):
    page.goto("chrome://sandbox/", wait_until="commit", timeout=5000)
    page.wait_for_function("document.body.innerText.length > 40", timeout=5000)
    info = page.locator("body").inner_text()
    check(all(v in info for v in ("Layer 1 Sandbox\tNamespace", "PID namespaces\tYes", "Network namespaces\tYes",
          "Seccomp-BPF sandbox\tYes", "Seccomp-BPF sandbox supports TSYNC\tYes", "You are adequately sandboxed.")))
    check(ctx.browser.version == "159.0.8154.58")
    client = ctx.new_cdp_session(page)
    client.send("Browser.setDownloadBehavior", {"behavior": "deny"})
    ns = [int(os.stat("/proc/self/ns/" + n).st_ino) for n in ("mnt", "pid", "net", "user", "ipc")]
    send(ready=True, ns=ns)
    return client


def before_click(client, node):
    """Arm a one-shot, read-only witness in an isolated JS world on the pinned DOM node."""
    frame = client.send("Page.getFrameTree")["frameTree"]["frame"]["id"]
    world = client.send("Page.createIsolatedWorld", {
        "frameId": frame, "worldName": "SwarmOS click observation",
    })["executionContextId"]
    target = client.send("DOM.resolveNode", {
        "nodeId": node, "executionContextId": world, "objectGroup": "swarm-click",
    })["object"]["objectId"]
    witness = client.send("Runtime.callFunctionOn", {
        "objectId": target, "objectGroup": "swarm-click", "functionDeclaration": """function() {
            let point = null;
            const see = (e) => {
                if (e.isTrusted && e.button === 0 && e.detail === 1 && e.composedPath().includes(this)) {
                    point = [e.clientX, e.clientY];
                    window.removeEventListener('click', see, true);
                }
            };
            window.addEventListener('click', see, true);
            return () => { window.removeEventListener('click', see, true); return point; };
        }""",
    })
    return witness["result"].get("objectId")


def clicked(client, witness, box):
    if not witness:
        return None
    result = client.send("Runtime.callFunctionOn", {
        "objectId": witness, "functionDeclaration": "function() {return this();}", "returnByValue": True,
    })
    coords = result["result"].get("value")
    x, y, width, height = box
    if (type(coords) is list and len(coords) == 2 and all(type(v) is int for v in coords)
            and x <= coords[0] < x+width and y <= coords[1] < y+height):
        return coords
    return None


def milliseconds(start):
    return (time.monotonic_ns() - start) // 1000000


def test_step(page, client, spec, row, sample, capture, start):
    op = spec["op"]
    # Exact, case-sensitive ID even in quirks mode. The input grammar never
    # permits selector metacharacters, whitespace or escapes.
    selector = '[id="' + spec["id"] + '"]'
    typed = selector
    if op in ("fill", "value"):
        typed += ":is(" + INPUTS + ")"
    if op == "click":
        typed = "button" + selector
    target = page.locator(typed)
    matches = page.locator(selector).count()
    if matches != 1:
        return "missing" if matches == 0 else "ambiguous"
    if target.count() != 1:
        return "unsupported"

    # Pin the light-DOM node through the browser, independently of page JS.
    # Use a typed handle for the operation. A replacement with the same id
    # cannot inherit the original node's readback.
    root = client.send("DOM.getDocument", {"depth": 0})["root"]["nodeId"]

    def nodes(query):
        return client.send("DOM.querySelectorAll", {"nodeId": root, "selector": query})["nodeIds"]

    original = nodes(typed)
    if len(original) != 1:
        return "unsupported"
    el = target.element_handle(timeout=750)

    def unchanged():
        return (el.get_attribute("id") == spec["id"] and page.locator(selector).count() == 1
                and nodes(selector) == original and nodes(typed) == original)

    if not el.is_visible():
        return "hidden"
    if (op in ("click", "fill") and not el.is_enabled()) or (op == "fill" and not el.is_editable()):
        return "unsupported"
    el.scroll_into_view_if_needed(timeout=850)
    rect = el.bounding_box()
    if not rect:
        return "hidden"
    x, y = math.floor(rect["x"]), math.floor(rect["y"])
    right = math.ceil(rect["x"] + rect["width"])
    bottom = math.ceil(rect["y"] + rect["height"])
    if not (0 <= x < right <= page.viewport_size["width"] and 0 <= y < bottom <= page.viewport_size["height"]):
        return "hidden"
    if not unchanged():
        return "unsupported"
    row["box"] = [x, y, right - x, bottom - y]
    if capture:
        # This image is evidence of the preceding state, never an input to a model.
        try:
            png = page.screenshot(type="png", timeout=750)
            if 0 < len(png) <= 96 * 1024:
                sample["image"] = base64.b64encode(png).decode("ascii")
        except BrowserError:
            pass
        if not unchanged() or el.bounding_box() != rect:
            sample["image"] = None
            return "unsupported"
    sample["elapsed_ms"] = milliseconds(start)
    if op == "click":
        witness = None
        if capture:
            try:
                witness = before_click(client, original[0])
            except BrowserError:
                pass
        sample["elapsed_ms"] = milliseconds(start)
        try:
            el.click(timeout=1200)
            try:
                sample["point"] = clicked(client, witness, row["box"])
            except BrowserError:
                pass
        finally:
            if capture:
                try:
                    client.send("Runtime.releaseObjectGroup", {"objectGroup": "swarm-click"})
                except BrowserError:
                    pass
        return "pass"
    if op == "fill":
        el.fill(spec["text"], timeout=1200)
    actual = el.inner_text() if op == "text" else el.input_value(timeout=750)
    if len(actual) > 16384 or not unchanged():
        return "unsupported"
    if not el.is_visible():
        return "hidden"
    try:
        row["actual_hash"] = digest(actual.encode("utf-8"))
    except UnicodeEncodeError:
        return "unsupported"
    return "pass" if actual == spec["text"] else "mismatch"


def run(ctx):
    page = ctx.pages[0]
    ctx.set_default_timeout(1500)
    client = sandbox(ctx, page)
    raw, steps, capture = parse(sys.stdin.buffer.readline(262145))
    start = time.monotonic_ns()
    built = build(raw)
    seen, issues = set(), set()
    results, replay = [], []

    def intercept(route):
        req = route.request
        if (req.url not in URLS or req.url in seen or req.method != "GET" or req.post_data is not None
                or req.resource_type != KINDS[URLS.index(req.url)] or req.frame != page.main_frame):
            issues.add("blocked")
            route.abort()
            return
        seen.add(req.url)
        i = URLS.index(req.url)
        route.fulfill(status=200, body=built[i], headers={
            "Content-Type": TYPES[i] + "; charset=utf-8", "Cache-Control": "no-store",
            "Content-Security-Policy": POLICY, "X-Content-Type-Options": "nosniff",
        })

    def policy():
        if ("blocked" in issues or len(ctx.pages) != 1 or page.url != URLS[0]
                or len(page.frames) != 1 or page.locator(FORBIDDEN).count()):
            return "blocked"
        if len(seen) != 3 or page.locator("script").count() != 1 or page.locator("link").count() != 1:
            return "assets"
        return "script" if "script" in issues else None

    def dismiss(dialog):
        issues.add("blocked")
        dialog.dismiss()

    ctx.route("**/*", intercept)
    page.on("dialog", dismiss)
    for ev in ("download", "popup", "websocket", "filechooser", "worker"):
        page.on(ev, lambda *_: issues.add("blocked"))
    page.on("pageerror", lambda *_: issues.add("script"))
    client.on("Audits.issueAdded", lambda e: issues.add("blocked")
              if e["issue"]["code"] == "ContentSecurityPolicyIssue" else None)
    client.send("Audits.enable")
    client.on("Log.entryAdded", lambda e: issues.add("blocked")
              if e["entry"]["source"] == "security" else None)
    client.send("Log.enable")
    failed = image = None
    try:
        page.goto(URLS[0], timeout=4000)
        code = policy()
        if not code:
            for i, spec in enumerate(steps):
                row = dict(op=spec["op"], id=spec["id"], ok=False, box=None, actual_hash=None)
                sample = dict(elapsed_ms=None, point=None, image=None)
                try:
                    status = test_step(page, client, spec, row, sample, capture, start)
                except BrowserTimeout:
                    status = "timeout"
                except BrowserError:
                    status = "unsupported"
                code = policy()
                if code:
                    break
                row["ok"] = status == "pass"
                results.append(row)
                if sample["elapsed_ms"] is None:
                    sample["elapsed_ms"] = milliseconds(start)
                replay.append(sample)
                if status != "pass":
                    code, failed = status, i
                    break
        if capture and code not in ("script", "blocked", "assets", "timeout"):
            try:
                png = page.screenshot(type="png", timeout=1500)
                if 0 < len(png) <= 480 * 1024:
                    image = base64.b64encode(png).decode("ascii")
            except BrowserError:
                pass
        violation = policy()
        if violation:
            code, failed, image = violation, None, None
    except BrowserError:
        code = "blocked" if "blocked" in issues else "timeout"
        failed = image = None
    if failed is None and results and not results[-1]["ok"]:
        results.pop()
        replay.pop()
    if not capture or code in ("script", "blocked", "assets", "timeout"):
        replay = []
    # Never forward a browser diagnostic, exception string or page text.
    send(ok=not code, code=code or "pass", step=failed, assets=[digest(data) for data in built],
         results=results, elapsed_ms=milliseconds(start), image=image, replay=replay)


if __name__ == "__main__":
    signal.alarm(20)
    guard()
    sys.path.insert(0, "/app/python")
    from playwright.sync_api import sync_playwright, TimeoutError as BrowserTimeout, Error as BrowserError
    slot = int(sys.argv[1])
    check(slot in (0, 1))
    args = ["--remote-debugging-pipe", "--user-data-dir=/home/agent/profile", "--no-first-run",
            "--no-default-browser-check", "--disable-background-networking", "--disable-sync",
            "--window-position=0,0", "--window-size=1240,944", "about:blank"]
    with sync_playwright() as api:
        browser = api.chromium.launch_persistent_context(
            "/home/agent/profile", executable_path="/app/chrome/chrome", headless=False,
            ignore_default_args=True, chromium_sandbox=True, accept_downloads=False,
            service_workers="block", args=args, timeout=10000, viewport=SIZES[slot])
        try:
            run(browser)
        finally:
            browser.close()
