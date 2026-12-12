# SPDX-License-Identifier: MIT
"""Offline v1 algorithm-policy regressions. All generated keys are SOFTWARE.

Synthetic P-256 signatures exercise the same wire profile as a Windows KSP.
Their acceptance demonstrates why a valid signature cannot attest hardware.
No Windows calls, persistent identities, credentials or remote services.
"""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, utils

if __package__:
    from . import check_work, check_research, check_queue, check_mcp
    from . import test_check_work, test_check_mcp, test_check_research, test_check_queue
else:
    import check_work, check_research, check_queue, check_mcp
    import test_check_work, test_check_mcp, test_check_research, test_check_queue

PLATFORM = "ES256-TPM-PCP"
ED = "Ed25519-SW"


class SoftwareP256:
    fixture_algorithm = PLATFORM

    def __init__(self):
        self.key = ec.generate_private_key(ec.SECP256R1())

    def public_key(self):
        return self

    def public_bytes_raw(self):
        return self.key.public_key().public_bytes(
            serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint)

    def sign(self, message):
        der = self.key.sign(message, ec.ECDSA(hashes.SHA256()))
        r, s = utils.decode_dss_signature(der)
        return r.to_bytes(32, "big") + s.to_bytes(32, "big")


def queue_fixture(root, key):
    build = test_check_queue.Synthetic(root)
    if key:
        build.key = key
    build.build()
    return build.base, build.pin


CASES = ((test_check_work.fixture, check_work.verify),
         (test_check_mcp.fixture, check_mcp.verify),
         (test_check_research.fixture, check_research.verify),
         (queue_fixture, check_queue.verify))


class TestAlgorithmPolicy(unittest.TestCase):
    def test_profile_is_selected_externally_for_all_verifiers(self):
        for fixture, verify in CASES:
            for profile, key in ((PLATFORM, SoftwareP256()), (ED, None)):
                with self.subTest(verify=verify.__module__, profile=profile), TemporaryDirectory() as temp:
                    args = fixture(Path(temp), key=key)
                    r = verify(*args, algorithm=profile)
                    self.assertTrue(r["complete"])
                    self.assertEqual(r["algorithm"], profile)
                    self.assertIs(r["hardware_attested"], False)
                    if profile == PLATFORM:
                        with self.assertRaises(check_work.Rejected):
                            verify(*args)  # No auto-detect from an untrusted envelope.
                    for bad in (PLATFORM if profile == ED else ED, "ES256", "", None):
                        with self.assertRaises(check_work.Rejected):
                            verify(*args, algorithm=bad)

    def test_wrong_key_same_curve_and_invalid_point(self):
        for fixture, verify in CASES:
            with self.subTest(verify=verify.__module__), TemporaryDirectory() as temp:
                args = fixture(Path(temp), key=SoftwareP256())
                pin = args[1].read_bytes()
                data = json.loads(pin)
                key = data["anchor" if "anchor" in data else "source"]["public_key"]
                public = SoftwareP256().public_bytes_raw().hex()
                for substituted in (public, "04" + "00"*64, "03" + "ff"*32, public.upper()):
                    args[1].write_bytes(pin.replace(key.encode(), substituted.encode()))
                    with self.assertRaises(check_work.Rejected):
                        verify(*args, algorithm=PLATFORM)

    def test_no_profile_or_signer_switch_inside_ledger(self):
        for fixture, verify in CASES:
            with self.subTest(verify=verify.__module__), TemporaryDirectory() as temp:
                args = fixture(Path(temp), key=SoftwareP256())
                log = next(args[0].rglob("receipts.jsonl"))
                lines = log.read_bytes().splitlines()
                original = json.loads(lines[-1])
                for field, value in (("alg", ED), ("signature", "00"*64),
                                     ("public_key", SoftwareP256().public_bytes_raw().hex())):
                    lines[-1] = json.dumps({**original, field: value}).encode()
                    log.write_bytes(b"\n".join(lines) + b"\n")
                    with self.assertRaises(check_work.Rejected):
                        verify(*args, algorithm=PLATFORM)

    def test_standalone_source_proof_and_optional_source_check(self):
        with TemporaryDirectory() as temp:
            bundle, pin, source = test_check_research.fixture(Path(temp), key=SoftwareP256())
            a = json.loads(pin.read_bytes())["source_anchor"]
            report = check_research.verify_sources(source, a, algorithm=PLATFORM)
            self.assertTrue(report["source_chain_verified"])
            self.assertFalse(report["hardware_attested"])
            self.assertEqual(report["algorithm"], PLATFORM)
            with self.assertRaises(check_work.Rejected):
                check_research.verify_sources(source, a)
            log = source / "receipts.jsonl"
            log.write_bytes(log.read_bytes().replace(PLATFORM.encode(), ED.encode(), 1))
            with self.assertRaises(check_work.Rejected):
                check_research.verify(bundle, pin, source, algorithm=PLATFORM)
            result = check_research.verify(bundle, pin, algorithm=PLATFORM)
            self.assertFalse(result["source_chain_verified"])

    def test_laptop_one_wire_vector(self):
        # This public fixture is cryptographic evidence only.
        folder = Path(__file__).resolve().parents[1] / "receipt_verifier" / "vectors"
        pin = check_work.parse((folder / "anchor.json").read_bytes())
        row = check_work.parse((folder / "receipt.jsonl").read_bytes())
        self.assertEqual(row["alg"], PLATFORM)
        self.assertEqual(row["public_key"], pin["public_key"])
        body = bytes.fromhex(row["body"])
        self.assertEqual(check_work.digest(body),
                         "8159630e5bb11a679f58a217e66cf47e820ec36380e52b6e8c4065a898cf0f55")
        check_work.pinned_checker(PLATFORM, pin["public_key"])(bytes.fromhex(row["signature"]), body)
        with self.assertRaises(check_work.Rejected):
            check_work.pinned_checker(ED, pin["public_key"])


if __name__ == "__main__":
    unittest.main()
