# SPDX-License-Identifier: MIT
"""In-memory keys, synthetic export packages and PNG samples. Office never runs."""
from io import BytesIO
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile
import zlib

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from . import check_powerpoint as checker, test_check_research as research
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    import check_powerpoint as checker, test_check_research as research
    from test_check_signatures import SoftwareP256, PLATFORM

encode, h = research.encode, research.h


def chunk(tag, data):
    return struct.pack(">I", len(data))+tag+data+struct.pack(">I", zlib.crc32(tag+data))


PALETTE = chunk(b"PLTE", bytes([13, 13, 13, 16, 60, 80, 251, 233, 220]))


def image(n=1, *, palette=PALETTE, mode=3, metadata=b"", samples=None, width=1600, tail=b""):
    header = struct.pack(">IIBBBBB", width, 900, 8, mode, 0, 0, 0)
    if samples is None:
        pixel = {2: b"\x55\x70\x10", 3: bytes([n]), 6: b"\x55\x70\x10\xff"}[mode]
        samples = (bytes(1+800*len(pixel))+pixel*800)*900
    if mode != 3:
        palette = b""
    return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR", header)+chunk(b"sRGB", b"\0")+
            chunk(b"gAMA", struct.pack(">I", 45455))+palette+metadata+
            chunk(b"pHYs", struct.pack(">IIB", 4724, 4724, 1))+
            chunk(b"IDAT", zlib.compress(samples)+tail)+chunk(b"IEND", b""))


def fixture(root, mode="", key=None):
    root = Path(root)
    key = key or Ed25519PrivateKey.generate()

    def package(kind):
        buf = BytesIO()
        with ZipFile(buf, "w") as z:
            z.writestr("[Content_Types].xml", b"<Types/>")
            z.writestr(kind, b"<synthetic/>")
            if kind == "ppt/presentation.xml":
                for i in ([1, 3] if mode == "gap" else [1, 2]):
                    z.writestr(f"ppt/slides/slide{i}.xml", b"<slide/>")
        return buf.getvalue()

    # Only the synthetic producer changes. Verify both real wire formats.
    with patch.object(research, "package", side_effect=package):
        bundle, bundle_pin, source = research.fixture(root, key=key)
    parent = json.loads(bundle_pin.read_bytes())["anchor"]
    run = "d"*32 if mode != "reuse" else parent["run"]
    folder, pin = root/("slides-"+run), root/"slides.pin.json"
    folder.mkdir()
    worker = h(b"approved synthetic companion")
    policy = encode([checker.POLICY, worker])
    deck = h((bundle/"Briefing.pptx").read_bytes())
    if mode == "wrong_deck":
        deck = h(b"other deck")
    plan = encode([checker.PROFILE, run, parent, deck, 2, [1600, 900], h(policy)])
    (folder/"plan.json").write_bytes(plan)
    actions = [("powerpoint.review", "prepared", parent["final_hash"], h(plan)),
               ("powerpoint.opened", "observed", h(plan), deck)]
    files, previous = [], deck
    for i in (1, 2):
        png, name = image(1 if mode == "duplicate" else i), f"Slide-{i:02}.png"
        (folder/name).write_bytes(png)
        files.append(dict(name=name, hash=h(png), bytes=len(png)))
        actions.append((f"powerpoint.slide.{i}", "verified", previous, h(png)))
        previous = h(png)
    if mode == "inventory":
        files[0]["bytes"] += 1
    (folder/"files.json").write_bytes(encode(files))
    actions += [("powerpoint.closed", "observed", previous, deck),
                ("powerpoint.finish", "verified", deck, h(encode(files)))]
    if mode == "missing_close":
        actions[-2] = ("powerpoint.slide.3", *actions[-2][1:])
    if mode == "wrong_order":
        actions[2], actions[3] = actions[3], actions[2]
    if mode == "wrong_signer":
        key = Ed25519PrivateKey.generate()
    anchor, ledger = research.chain(key, run, h(plan), policy, actions, mode)
    (folder/"receipts.jsonl").write_bytes(ledger)
    (folder/"anchor.json").write_bytes(encode(anchor))
    pin.write_text(json.dumps(dict(anchor=anchor, worker=worker), sort_keys=True), encoding="utf8")
    return (folder, pin, bundle, bundle_pin), source


class PowerPointVerification(unittest.TestCase):
    def test_signed_render_and_optional_acquisition(self):
        with TemporaryDirectory() as tmp:
            args, source = fixture(tmp)
            self.assertFalse(checker.verify(*args)["acquisition_chain_checked"])
            result = checker.verify(*args, source_proof=source)
            self.assertEqual((result["slides"], result["receipts"]), (2, 6))
            self.assertTrue(result["acquisition_chain_checked"])
            self.assertFalse(result["hardware_attested"])
            (source/"receipts.jsonl").write_bytes(b"")
            with self.assertRaises(ValueError):
                checker.verify(*args, source_proof=source)

    def test_platform_wire_requires_explicit_profile(self):
        with TemporaryDirectory() as tmp:
            args, source = fixture(tmp, key=SoftwareP256())
            with self.assertRaises(ValueError):
                checker.verify(*args)
            result = checker.verify(*args, source_proof=source, algorithm=PLATFORM)
            self.assertFalse(result["hardware_attested"])

    def test_resigned_inconsistencies(self):
        for mode in ("wrong_deck", "duplicate", "inventory", "missing_close", "wrong_order",
                     "wrong_signer", "reuse", "gap", "previous", "merkle", "flow", "policy",
                     "tool", "signature_scope", "rollback"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                args, _ = fixture(tmp, mode)
                with self.assertRaises(ValueError):
                    checker.verify(*args)

    def test_exact_local_bytes_and_trusted_pins(self):
        with TemporaryDirectory() as tmp:
            args, _ = fixture(tmp)
            folder, pin, bundle, _ = args
            for target in [folder/name for name in ("Slide-01.png", "files.json", "plan.json",
                                                      "anchor.json", "receipts.jsonl")] + [bundle/"Briefing.pptx"]:
                original = target.read_bytes()
                target.write_bytes(original+b" ")
                with self.subTest(file=target.name), self.assertRaises(ValueError):
                    checker.verify(*args)
                target.write_bytes(original)
            trusted = pin.read_bytes()
            pin.write_bytes(encode(dict(json.loads(trusted), worker=h(b"untrusted"))))
            with self.assertRaises(ValueError):
                checker.verify(*args)
            pin.write_bytes(trusted)
            (folder/"Slide-03.png").write_bytes(image())
            with self.assertRaises(ValueError):
                checker.verify(*args)

    def test_indexed_rgb_and_rgba(self):
        for mode in (2, 3, 6):
            checker.raster(image(mode=mode))
        # Reconstruct a Sub-filtered row, reaching an out-of-range index
        # after the threshold of different pixels was already met.
        sub = bytes([1, 0, 1])+bytes(1596)+bytes([1, 1])
        valid = (bytes(801)+b"\x01"*800)*899
        with self.assertRaises(ValueError):
            checker.raster(image(samples=valid+sub))

    def test_reject_malformed_untrusted_rasters(self):
        valid = image()
        for i, bad in enumerate([
            valid+b"payload", valid[:-1], valid[:30]+bytes([valid[30]^1])+valid[31:],
            image(width=1599), image(0), image(3), image(tail=b"extra"),
            image(palette=b""), image(palette=PALETTE*2), image(palette=chunk(b"PLTE", bytes(7))),
            image(palette=chunk(b"PLTE", bytes(771))), image(palette=chunk(b"PLTE", bytes(9))),
            image(metadata=chunk(b"bKGD", b"\3")), image(metadata=chunk(b"gAMA", bytes(4))),
            image(metadata=chunk(b"acTL", bytes(8))), image(metadata=chunk(b"tEXt", b"note")),
            image(samples=(b"\5"+bytes(1600))*900), image(samples=bytes(1601*900+1)),
        ]):
            with self.subTest(case=i), self.assertRaises(ValueError):
                checker.raster(bad)


if __name__ == "__main__":
    unittest.main()
