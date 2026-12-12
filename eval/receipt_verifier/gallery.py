# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Offline Commons gallery v1. Only completed galleries are accepted."""

from hashlib import sha256
import json


def digest(data):
    return sha256(data).hexdigest()


def dimensions(data, require):
    """Read the frame size without decompressing pixels or interpreting metadata."""
    require(data.startswith(b"\xff\xd8") and data.endswith(b"\xff\xd9"), "bad JPEG boundary")
    pos = 2
    while pos + 4 <= len(data):
        require(data[pos] == 255, "bad JPEG marker")
        pos += 1
        while pos < len(data) and data[pos] == 255:
            pos += 1
        require(pos + 3 <= len(data), "truncated JPEG marker")
        kind = data[pos]
        pos += 1
        length = int.from_bytes(data[pos:pos+2], "big")
        require(2 <= length <= len(data) - pos and kind not in (0, 216, 217, 218),
                "invalid JPEG header")
        if kind in (192, 193, 194):
            require(length >= 11 and length == 8 + 3 * data[pos+7], "invalid JPEG frame")
            return int.from_bytes(data[pos+5:pos+7], "big"), int.from_bytes(data[pos+3:pos+5], "big")
        pos += length
    require(False, "missing JPEG frame")


class Gallery:
    policy = digest(b"commons.thumbnails.v1")

    def __init__(self, root, plan_hash, candidates, require, binary, unique, *, retries=False,
                 interrupted=False):
        self.root, self.require = root, require
        self.retries = retries
        self.interrupted = interrupted
        self.stopped = self.failed_writes = 0
        self.failed_fetches = self.blocked_duplicates = 0
        self.picked = set()
        require(plan_hash is not None, "gallery requires a reviewed plan digest")
        if candidates is not None:
            binary(candidates, 32)
        self.pinned = candidates is not None
        self.plan = plan_hash

        def document(raw, *, sorted_keys=True):
            try:
                obj = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
                encoded = json.dumps(obj, sort_keys=sorted_keys, separators=(",", ":"),
                                     ensure_ascii=False, allow_nan=False).encode()
            except (ValueError, RecursionError):
                require(False, "invalid gallery JSON")
            require(encoded == raw, "expected compact sorted UTF-8 gallery JSON")
            return obj

        raw = self.read("plan.json", 65536)
        require(digest(raw) == plan_hash, "gallery plan changed")
        plan = document(raw)
        require(type(plan) is dict and plan.keys() == {"v", "provider", "policy", "query", "count", "workers"}
                and type(plan["v"]) is int and plan["v"] == 1
                and plan["provider"] == "Wikimedia Commons" and plan["policy"] == "commons.thumbnails.v1"
                and type(plan["query"]) is str and plan["query"].strip()
                and all(type(plan[k]) is int and 1 <= plan[k] <= 256 for k in ("count", "workers")),
                "invalid gallery plan")
        self.count, self.workers = plan["count"], plan["workers"]
        raw = self.read("candidates.json", 4 * 1024 * 1024)
        self.candidates = digest(raw)
        require(not self.pinned or candidates == self.candidates, "candidate pin mismatch")
        choices = document(raw, sorted_keys=False)
        require(type(choices) is list and self.count <= len(choices) <= 8192, "bad candidate list")
        provenance = ("source", "title", "author", "license")
        members = set()
        for choice in choices:
            require(type(choice) is dict and choice.keys() == {*provenance, "thumbnail"}
                    and all(type(v) is str for v in choice.values()), "invalid gallery candidate")
            members.add(tuple(choice[k] for k in provenance))
        self.sources = {digest(item[0].encode()) for item in members if item[0].startswith(
            ("https://upload.wikimedia.org/", "https://commons.wikimedia.org/"))}
        selected, outputs = set(), set()
        raw = self.read("photos.json", 2 * 1024 * 1024)
        self.manifest = digest(raw)
        self.photos = document(raw)
        require(type(self.photos) is list and len(self.photos) <= self.count
                and (interrupted or len(self.photos) == self.count), "gallery size mismatch")
        fields = set("slot agent source title author license file hash input_hash width height".split())
        self.pending = {f"{s}.{s % self.workers}": ("pick", None, 0, None, None) for s in range(self.count)}
        previous = -1
        for photo in self.photos:
            require(type(photo) is dict and photo.keys() == fields, "invalid gallery fields")
            slot = photo["slot"]
            require(type(slot) is int and previous < slot < self.count, "unordered gallery slot")
            previous = slot
            agent = slot % self.workers
            require(type(photo["agent"]) is int and photo["agent"] == agent
                    and photo["file"] == f"{slot+1:02}.jpg"
                    and all(type(photo[k]) is str for k in provenance)
                    and photo["source"].startswith(("https://upload.wikimedia.org/", "https://commons.wikimedia.org/"))
                    and all(type(photo[k]) is int and 0 < photo[k] <= 65535 for k in ("width", "height")),
                    "invalid gallery item")
            require(tuple(photo[k] for k in provenance) in members and photo["source"] not in selected,
                    "unlisted or repeated gallery selection")
            selected.add(photo["source"])
            binary(photo["hash"], 32)
            binary(photo["input_hash"], 32)
            require(photo["hash"] not in outputs, "repeated gallery output")
            outputs.add(photo["hash"])
            self.pending[f"{slot}.{agent}"] = ("pick", photo, 0, None, None)
        self.searched = self.finished = False

    def read(self, name, limit):
        path = self.root / name
        self.require(not path.is_symlink() and path.is_file(), "expected ordinary gallery file")
        with path.open("rb") as source:
            data = source.read(limit + 1)
        self.require(0 < len(data) <= limit, "invalid gallery file size")
        return data

    def observe(self, body):
        require = self.require
        tools = body["tool_invocations"]
        require(len(tools) == 1 and not self.finished, "unexpected gallery operation")
        event = tools[0], body["status"], body["pre_state_hash"], body["post_state_hash"]
        if not self.searched:
            require(event == ("gallery.search", "observed", self.plan, self.candidates), "invalid gallery search")
            self.searched = True
        elif tools[0] == "gallery.finish":
            status = "failed" if self.interrupted else "verified"
            require(event == ("gallery.finish", status, self.plan, self.manifest)
                    and all(state[1] is None for state in self.pending.values()), "invalid gallery finish")
            self.finished = True
        else:
            label = tools[0].split(".", 2)[-1]
            require(label in self.pending, "unknown or repeated gallery slot")
            stage, photo, attempts, url, fetched = self.pending[label]
            if self.interrupted and stage == "pick" and event == (
                    "gallery.pick." + label, "blocked", self.candidates, self.candidates):
                require(photo is None, "blocked slot in output manifest")
                self.stopped += 1
                del self.pending[label]
            elif stage == "pick":
                url = event[3]
                require(event == ("gallery.pick." + label, "applied", self.candidates, url)
                        and url in self.sources and url not in self.picked, "invalid gallery selection")
                self.picked.add(url)
                self.pending[label] = ("fetch", photo, attempts + 1, url, None)
            elif stage == "fetch" and event[:3] == ("gallery.fetch." + label, "observed", url):
                self.pending[label] = ("resolve", photo, attempts, url, event[3])
            elif self.interrupted and stage == "resolve" and event == (
                    "gallery.write." + label, "failed", fetched, fetched):
                require(photo is None, "failed write in output manifest")
                self.failed_writes += 1
                del self.pending[label]
            elif stage == "resolve" and photo is not None and event == (
                    "gallery.write." + label, "verified", fetched, photo["hash"]):
                require(fetched == photo["input_hash"] and url == digest(photo["source"].encode()),
                        "gallery write does not match selection")
                del self.pending[label]
            else:
                require(self.retries and (attempts < 3 or self.interrupted and photo is None),
                        "unexpected gallery retry or transition")
                if stage == "fetch":
                    require(event == ("gallery.fetch." + label, "failed", url, url),
                            "invalid failed fetch")
                    self.failed_fetches += 1
                else:
                    require(event == ("gallery.duplicate." + label, "blocked", fetched, fetched),
                            "invalid duplicate block")
                    self.blocked_duplicates += 1
                if attempts == 3:
                    del self.pending[label]
                else:
                    self.pending[label] = ("pick", photo, attempts, None, None)

    def result(self):
        self.require(self.finished, "incomplete gallery")
        total = 0
        for photo in self.photos:
            data = self.read(photo["file"], 16 * 1024 * 1024)
            total += len(data)
            self.require(total <= 256 * 1024 * 1024, "gallery exceeds byte budget")
            self.require(digest(data) == photo["hash"], "JPEG digest mismatch")
            self.require(dimensions(data, self.require) == (photo["width"], photo["height"]),
                         "JPEG dimensions mismatch")
        return dict(gallery_photos=len(self.photos), gallery_bytes=total, candidates_sha256=self.candidates,
                    gallery_complete=not self.interrupted, gallery_blocked_picks=self.stopped,
                    gallery_failed_writes=self.failed_writes, gallery_unfinished_slots=len(self.pending),
                    gallery_failed_fetches=self.failed_fetches, gallery_duplicate_blocks=self.blocked_duplicates,
                    candidates_pinned=self.pinned, gallery_manifest_sha256=self.manifest,
                    remote_source_verified=False)
