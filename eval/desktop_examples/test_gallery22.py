# SPDX-License-Identifier: MIT
"""Offline replay of the reviewed gallery. Do not trust an anchor in isolation."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import unittest


class DesktopGallery(unittest.TestCase):
    def test_public_gallery_record(self):
        here = Path(__file__).resolve().parent
        evidence = here / "gallery22"
        directory = evidence / "run"
        raw = (evidence / "pin.json").read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         "9ef0d4c200b6c833fc1ce870627b85ae26615cd16a9080dc5806592a4991074c")
        expected = json.loads(raw)
        anchor = directory / "anchor.json"
        self.assertEqual(json.loads(anchor.read_bytes()), expected["anchor"])
        result = subprocess.run([
            sys.executable, "-B", str(here.parent / "receipt_verifier" / "verify.py"),
            str(directory / "receipts.jsonl"), "--anchor", str(anchor),
            "--nonce", expected["anchor"]["nonce"], "--gallery", str(directory),
            "--plan-sha256", expected["plan_hash"],
            "--candidates-sha256", expected["candidates_hash"],
        ], check=True, capture_output=True, timeout=25)
        data = json.loads(result.stdout)
        self.assertIs(data["verified"], True)
        self.assertEqual(data["records"], 23)
        self.assertEqual(data["gallery_photos"], 7)
        self.assertEqual(data["gallery_manifest_sha256"], expected["photos_hash"])
        self.assertEqual(data["final_hash"], expected["anchor"]["final_hash"])
        self.assertIs(data["hardware_attested"], False)
        self.assertIs(data["remote_source_verified"], False)
