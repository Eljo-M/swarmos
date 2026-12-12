# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Freshly signed seven-slot traces with a small grayscale JPEG and no network."""

from base64 import b64decode
from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import BytesIO, StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

if __package__:
    from . import audit_gallery
    from . import test_verify as signed
    from .verify import Rejected, main, verify
else:
    import audit_gallery
    import test_verify as signed
    from verify import Rejected, main, verify


JPEG = b64decode(
    "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwg"
    "JC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAACAAMBAREA/8QAFAABAAAAAAAAAAAAAAAA"
    "AAAACP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AP7//2Q==")


def digest(data):
    return sha256(data).hexdigest()


def encode(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


class GalleryTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.signer = signed.ReceiptTests()
        self.signer.setUp()
        self.plan = dict(v=1, count=7, workers=3, query="Café", provider="Wikimedia Commons",
                         policy="commons.thumbnails.v1")
        self.photos, self.candidates = [], []
        for i in range(7):
            name = f"{i+1:02}.jpg"
            data = JPEG[:2] + b"\xff\xfe\x00\x03" + bytes([i]) + JPEG[2:]
            (self.root / name).write_bytes(data)
            item = dict(title=f"File:Gray-{i}.jpg", source=f"https://commons.wikimedia.org/wiki/File:Gray-{i}.jpg",
                        license="CC0", author="Test")
            self.candidates.append(dict(item, thumbnail=f"https://upload.wikimedia.org/{i}.jpg"))
            self.photos.append(dict(item, slot=i, agent=i % 3, file=name, hash=digest(data),
                                    input_hash=digest(bytes([i])), width=3, height=2))

    def sign(self, mutate=None, policy=b"commons.thumbnails.v1"):
        def save(name, value):
            raw = encode(value)
            (self.root / name).write_bytes(raw)
            return digest(raw)

        plan = save("plan.json", self.plan)
        candidates = save("candidates.json", self.candidates)
        manifest = save("photos.json", getattr(self, "manifest", self.photos))
        events = [["gallery.search", "observed", plan, candidates]]
        lanes = []
        for i, p in enumerate(self.photos):
            suffix = f".{i}.{i % 3}"
            url = digest(p["source"].encode())
            lanes.append([["gallery.pick" + suffix, "applied", candidates, url],
                          ["gallery.fetch" + suffix, "observed", url, p["input_hash"]],
                          ["gallery.write" + suffix, "verified", p["input_hash"], p["hash"]]])
        for stage in range(3):
            events.extend(lanes[i][stage] for i in (2, 0, 1, 5, 3, 4, 6))
        events.append(["gallery.finish", "verified", plan, manifest])
        if mutate:
            mutate(events)
        previous = "0" * 64
        leaves, lines = [], []
        nonce = digest(b"gallery challenge")
        for seq, (tool, status, before, after) in enumerate(events):
            leaves.append(after)
            raw = encode(dict(v=1, run="photos", seq=seq, previous=previous, nonce=nonce,
                              plan_hash=plan, pre_state_hash=before, post_state_hash=after,
                              policy_proof=digest(policy), status=status, tool_invocations=[tool],
                              rollback_pointer="none", merkle_root=signed.tree(leaves)))
            previous = digest(raw)
            signature = self.signer.key.sign(b"SwarmOS/receipt/v1\0" + raw)
            lines.append(encode(dict(alg="Ed25519-SW", public_key=self.signer.public,
                                     body=raw.hex(), signature=signature.hex())))
        anchor = dict(v=1, public_key=self.signer.public, nonce=nonce, count=len(events),
                      run="photos", final_hash=previous)
        self.anchor = anchor
        self.options = dict(anchor, gallery=self.root, plan_sha256=plan)
        self.stream = b"\n".join(lines)

    def check(self, **options):
        return verify(BytesIO(self.stream), **(self.options | options))

    def test_interleaved_slots(self):
        self.sign()
        result = self.check()
        self.assertEqual((result["gallery_photos"], result["records"]), (7, 23))
        self.assertFalse(result["remote_source_verified"])
        self.assertFalse(result["candidates_pinned"])
        self.assertTrue(self.check(candidates_sha256=digest(encode(self.candidates)))["candidates_pinned"])
        for key, value in [("candidates_sha256", "0"*64), ("plan_sha256", None),
                           ("policy_sha256", "0"*64), ("work_plan", b"{}"), ("gallery", None)]:
            with self.subTest(key=key), self.assertRaises(Rejected):
                self.check(**{key: value})

    def test_signed_transitions(self):
        for index, column, value in [
            (0, 3, "1"*64), (1, 0, "gallery.pick.2.1"), (1, 2, "1"*64),
            (2, 0, "gallery.pick.2.2"), (3, 1, "failed"), (7, 3, "2"*64),
            (8, 0, "gallery.write.2.2"), (8, 2, "3"*64), (9, 3, "4"*64),
            (15, 2, "5"*64), (17, 3, "6"*64), (-1, 2, "7"*64), (-1, 3, "8"*64)]:
            with self.subTest(index=index, column=column), self.assertRaises(Rejected):
                self.sign(lambda e: e[index].__setitem__(column, value))
                self.check()
        for edit in [lambda e: e.pop(), lambda e: e.insert(5, e[4])]:
            self.sign(edit)
            with self.assertRaisesRegex(Rejected, "receipt count"):
                self.check()
        self.sign(policy=b"other")
        with self.assertRaisesRegex(Rejected, "policy"):
            self.check()

    def test_signed_metadata(self):
        for key, value in [("width", 9), ("height", False), ("file", "../01.jpg"),
                           ("slot", False), ("agent", 1), ("license", "unknown"),
                           ("source", self.photos[1]["source"]), ("author", "other"),
                           ("input_hash", "bad0"), ("hash", "0"*64)]:
            old = self.photos[0][key]
            self.photos[0][key] = value
            self.sign()
            with self.subTest(key=key), self.assertRaises(Rejected):
                self.check()
            self.photos[0][key] = old
        self.photos[1].update({k: self.photos[0][k] for k in ("title", "source")})
        self.sign()
        with self.assertRaisesRegex(Rejected, "repeated"):
            self.check()

    def test_reject_altered_files(self):
        self.sign()
        for path in list(self.root.iterdir()):
            raw = path.read_bytes()
            path.write_bytes(raw + b" ")
            with self.subTest(name=path.name), self.assertRaises(Rejected):
                self.check()
            path.write_bytes(raw)
        for data in (b"invalid", b"\xff\xd8\xff\xd9", b"\xff\xd8\xff\xc0\xff\xff\xff\xd9"):
            (self.root / "01.jpg").write_bytes(data)
            self.photos[0]["hash"] = digest(data)
            self.sign()
            with self.assertRaisesRegex(Rejected, "JPEG"):
                self.check()

    def test_bounded_retry_profile(self):
        for i in range(3):
            source = f"https://commons.wikimedia.org/wiki/File:Spare-{i}.jpg"
            self.candidates.append(dict(self.candidates[0], source=source))
        candidate_hash = digest(encode(self.candidates))
        urls = [digest(c["source"].encode()) for c in self.candidates[-3:]]
        duplicate = self.photos[2]["input_hash"]
        retries = [
            ["gallery.pick.0.0", "applied", candidate_hash, urls[0]],
            ["gallery.fetch.0.0", "failed", urls[0], urls[0]],
            ["gallery.pick.0.0", "applied", candidate_hash, urls[1]],
            ["gallery.fetch.0.0", "observed", urls[1], duplicate],
            ["gallery.duplicate.0.0", "blocked", duplicate, duplicate]]

        def insert(events):
            events[2:2] = [e.copy() for e in retries]

        self.sign(insert)
        with self.assertRaisesRegex(Rejected, "receipt count"):
            self.check()
        report = self.check(gallery_retries=True)
        self.assertEqual((report["gallery_failed_fetches"], report["gallery_duplicate_blocks"],
                          report["records"]), (1, 1, 28))
        for step, field, value in [(2, 3, "e"*64), (3, 2, urls[1]), (3, 3, urls[1]),
                                   (4, 3, urls[0]), (5, 2, urls[0]), (6, 3, urls[0]),
                                   (6, 0, "gallery.duplicate.2.2"), (6, 1, "observed"),
                                   (7, 3, urls[2]), (-1, 1, "failed")]:
            def edit(events):
                insert(events)
                events[step][field] = value
            self.sign(edit)
            with self.subTest(step=step, field=field), self.assertRaises(Rejected):
                self.check(gallery_retries=True)
        retries.extend([["gallery.pick.0.0", "applied", candidate_hash, urls[2]],
                        ["gallery.fetch.0.0", "failed", urls[2], urls[2]]])
        self.sign(insert)
        with self.assertRaisesRegex(Rejected, "retry"):
            self.check(gallery_retries=True)
        with self.assertRaisesRegex(Rejected, "retries require"):
            self.check(gallery_retries=True, gallery=None)

    def test_sparse_failed_run_is_audit_only(self):
        self.manifest = [p for p in self.photos if p["slot"] not in (0, 4)]

        def interrupted(events):
            # Slot zero stops at selection, slot four cannot persist its result.
            events[2][1:4] = ["blocked", events[2][2], events[2][2]]
            events[20][1:4] = ["failed", events[20][2], events[20][2]]
            del events[16], events[9]
            events[-1][1] = "failed"

        self.sign(interrupted)
        with self.assertRaises(Rejected):
            self.check(gallery_retries=True)
        report = self.check(gallery_retries=True, interrupted_gallery=True)
        self.assertFalse(report["verified"])
        self.assertFalse(report["gallery_complete"])
        self.assertTrue(report["chain_verified"])
        self.assertEqual((report["gallery_photos"], report["gallery_blocked_picks"],
                          report["gallery_failed_writes"]), (5, 1, 1))
        (self.root / "anchor.json").write_bytes(encode(self.anchor))
        (self.root / "receipts.jsonl").write_bytes(self.stream)
        args = [str(self.root), "--anchor", str(self.root / "anchor.json"),
                "--plan-sha256", self.options["plan_sha256"], "--nonce", self.anchor["nonce"],
                "--candidates-sha256", digest(encode(self.candidates))]
        with redirect_stdout(StringIO()) as result:
            self.assertEqual(audit_gallery.main(args), 2)
        self.assertFalse(json.loads(result.getvalue())["verified"])
        with redirect_stderr(StringIO()):
            self.assertEqual(audit_gallery.main(args[:-1] + ["0"*64]), 1)
        for index, column, value in [(2, 3, "a"*64), (18, 3, "a"*64), (-1, 1, "verified")]:
            def tamper(events):
                interrupted(events)
                events[index][column] = value
            self.sign(tamper)
            with self.assertRaises(Rejected):
                self.check(gallery_retries=True, interrupted_gallery=True)

    def test_empty_failed_manifest_and_wrong_terminal(self):
        self.manifest = []

        def stop(events):
            del events[1:-1]
            events[-1][1] = "failed"

        self.sign(stop)
        report = self.check(interrupted_gallery=True)
        self.assertEqual(report["gallery_photos"], 0)
        self.assertFalse(report["verified"])
        with self.assertRaises(Rejected):
            self.check(gallery_retries=True)
        del self.manifest
        self.sign()
        with self.assertRaises(Rejected):
            self.check(interrupted_gallery=True)

    def test_every_interrupted_stream_and_repinned_prefix(self):
        self.sign()
        rows = self.stream.splitlines()
        for cut in range(len(rows)):
            with self.subTest(cut=cut):
                with self.assertRaisesRegex(Rejected, "incomplete receipt stream"):
                    verify(BytesIO(b"\n".join(rows[:cut])), **self.options)
                if cut:
                    last = bytes.fromhex(json.loads(rows[cut-1])["body"])
                    # Even a matching terminal anchor cannot turn a prefix into success.
                    partial = self.options | dict(count=cut, final_hash=digest(last))
                    with self.assertRaisesRegex(Rejected, "gallery receipt count"):
                        verify(BytesIO(b"\n".join(rows[:cut])), **partial)

    def test_stop_or_retry_cannot_masquerade_as_first_attempt_success(self):
        for index in range(15, 22):
            with self.subTest(write=index):
                # These are adversarial events against the success-only profile.
                # Keep a valid signature, root, record count and terminal digest.
                for name, status in (("gallery.stop", "blocked"), ("gallery.retry", "failed")):
                    def replace(events):
                        events[index][:2] = [name, status]
                    self.sign(replace)
                    with self.assertRaises(Rejected):
                        self.check()
                self.sign(lambda events: events.insert(index, events[index].copy()))
                with self.assertRaisesRegex(Rejected, "gallery receipt count"):
                    self.check()

    def test_cli_consume_only_after_file_readback(self):
        self.sign()
        folder = self.root
        (folder / "anchor.json").write_bytes(encode(self.anchor))
        (folder / "receipts.jsonl").write_bytes(self.stream)
        db = folder / "ledger.db"
        args = [str(folder / "receipts.jsonl"), "--anchor", str(folder / "anchor.json"),
                "--nonce", self.anchor["nonce"], "--plan-sha256", self.options["plan_sha256"],
                "--gallery", str(folder), "--consume-in", str(db)]
        with redirect_stderr(StringIO()), redirect_stdout(StringIO()):
            for image in sorted(folder.glob("*.jpg")):
                original = image.read_bytes()
                with self.subTest(name=image.name):
                    image.rename(image.with_suffix(".part"))
                    self.assertEqual(main(args), 1)
                    self.assertFalse(db.exists())
                    for cut in (0, 1, len(original)//2, len(original)-1):
                        image.write_bytes(original[:cut])
                        self.assertEqual(main(args), 1)
                        self.assertFalse(db.exists())
                    image.with_suffix(".part").replace(image)
            self.assertEqual(main(args), 0)
            self.assertEqual(main(args), 1)
