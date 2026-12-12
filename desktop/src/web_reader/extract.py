# SPDX-License-Identifier: MIT
"""One bounded data projection. No URL, headers, credentials or host paths."""
import hashlib
from html.parser import HTMLParser
import json
import os
import resource
import socket
import sys
import unicodedata


def require(ok):
    if not ok:
        raise ValueError("Reader boundary unavailable")


def boundary():
    require(os.getuid() != 0 and os.listdir("/home") == ["agent"])
    require(os.statvfs("/").f_flag & os.ST_RDONLY)
    require(not os.getenv("WSL_INTEROP"))
    require(not any(os.path.exists(p) for p in (
        "/mnt/c", "/mnt/wslg", "/run/WSL", "/etc/resolv.conf",
        "/proc/sys/fs/binfmt_misc/WSLInterop")))
    require(socket.if_nameindex() == [(1, "lo")])
    with open("/proc/self/status", encoding="ascii") as stream:
        status = dict(line.strip().split(":", 1) for line in stream if ":" in line)
    require(int(status["CapEff"], 16) == 0 and int(status["NoNewPrivs"]) == 1)
    for key, limit in ((resource.RLIMIT_CPU, 3), (resource.RLIMIT_AS, 128 << 20),
                       (resource.RLIMIT_CORE, 0), (resource.RLIMIT_FSIZE, 0),
                       (resource.RLIMIT_NOFILE, 32), (resource.RLIMIT_NPROC, 0)):
        resource.setrlimit(key, (limit, limit))


def clean(text, n):
    flat = "".join(" " if unicodedata.category(c) in {"Cf", "Cc", "Cs", "Zl", "Zp"} else c
                   for c in text)
    return " ".join(flat.split())[:n].strip()


class Reader(HTMLParser):
    omit = set("script style template noscript iframe frameset object canvas svg math nav "
               "form select button textarea audio video footer dialog".split())
    void = set("area base br col embed hr img input link meta param source track wbr".split())
    boundary = set("article div section p li blockquote tr td h1 h2 h3 h4 h5 h6 br hr pre main".split())

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack = []
        self.title = []
        self.body = []
        self.main = []
        self.count = 0

    def handle_starttag(self, tag, attributes):
        self.count += 1
        require(self.count <= 24000 and len(self.stack) < 192)
        attrs = dict(attributes)
        if tag in self.boundary:
            self.handle_data(" ")
        if tag in self.void:
            return
        parent = self.stack[-1][1] if self.stack else "body"
        hidden = ("hidden" in attrs or attrs.get("aria-hidden") == "true" or
                  attrs.get("role") == "navigation" or
                  "display:none" in (attrs.get("style") or "").lower().replace(" ", ""))
        if parent == "skip" or tag in self.omit or hidden:
            mode = "skip"
        elif tag == "title":
            mode = "title"
        elif tag == "head" or parent == "head" and tag != "body":
            mode = "head"
        elif tag == "main" or attrs.get("role") == "main":
            mode = "main"
        else:
            mode = parent
        self.stack.append((tag, mode))

    def handle_endtag(self, tag):
        for i in range(len(self.stack) - 1, -1, -1):
            if self.stack[i][0] == tag:
                del self.stack[i:]
                break
        if tag in self.boundary or tag in self.omit:
            self.handle_data(" ")

    def handle_data(self, data):
        mode = self.stack[-1][1] if self.stack else "body"
        if mode == "title":
            self.title.append(data)
        elif mode in {"body", "main"}:
            self.body.append(data)
            if mode == "main":
                self.main.append(data)


def project(raw, kind):
    require(0 < len(raw) <= (1 << 20) and b"\x00" not in raw)
    text = raw.decode("utf-8-sig")
    if kind == "html":
        doc = Reader()
        doc.feed(text)
        doc.close()
        title = clean("".join(doc.title), 200)
        excerpt = clean("".join(doc.main), 3000) or clean("".join(doc.body), 3000)
    else:
        require(kind == "plain")
        title, excerpt = "", clean(text, 3000)
    require(excerpt)
    return dict(title=title, excerpt=excerpt, digest=hashlib.sha256(raw).hexdigest())


if __name__ == "__main__":
    boundary()
    output = project(sys.stdin.buffer.read((1 << 20) + 1), sys.argv[1])
    print(json.dumps(output, ensure_ascii=False, separators=(",", ":")), flush=True)
