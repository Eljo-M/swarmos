# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Measure a local Windows Platform Crypto Provider signature over a v1 observation."""

import argparse
from contextlib import contextmanager
import ctypes as c
from hashlib import sha256
import json
from pathlib import Path
import re
import secrets
import struct
import sys


PROVIDER = "Microsoft Platform Crypto Provider"
SILENT = 0x40
HARDWARE = 1


def check(result, operation):
    if result:
        raise OSError(f"{operation} failed with 0x{result & 0xffffffff:08x}")


def tpm_version():
    info = (c.c_uint32 * 4)()
    tbs = c.WinDLL("tbs.dll", winmode=0x800)
    check(tbs.Tbsi_GetDeviceInfo(c.sizeof(info), c.byref(info)), "TPM device query")
    if info[1] != 2:
        raise RuntimeError("TPM 2.0 required")
    return info[1]


class PlatformKey:
    """Own an unnamed CNG signing handle. Never request a private blob or a software fallback."""

    def __init__(self, api, handle):
        self.api = api
        self.handle = handle

    def number(self, name):
        value = c.c_uint32()
        size = c.c_uint32()
        check(self.api.NCryptGetProperty(self.handle, name, c.byref(value), 4,
                                         c.byref(size), SILENT), name)
        if size.value != 4:
            raise ValueError("unexpected property size")
        return value.value

    def public_point(self):
        blob = c.create_string_buffer(72)
        length = c.c_uint32()
        check(self.api.NCryptExportKey(self.handle, None, "ECCPUBLICBLOB", None, blob,
                                        len(blob), c.byref(length), SILENT), "public export")
        if length.value != 72 or blob.raw[:8] != b"ECS1" + struct.pack("<I", 32):
            raise ValueError("unexpected CNG public key")
        return b"\x04" + blob.raw[8:]

    def sign(self, raw):
        digest = sha256(b"SwarmOS/receipt/v1\0" + raw).digest()
        signature = c.create_string_buffer(64)
        size = c.c_uint32()
        check(self.api.NCryptSignHash(self.handle, None, digest, len(digest),
                                       signature, len(signature), c.byref(size), SILENT), "sign")
        if size.value != 64:
            raise ValueError("unexpected P-256 signature size")
        return signature.raw


@contextmanager
def signing_key():
    if sys.platform != "win32":
        raise RuntimeError("requires Windows")
    version = tpm_version()
    api = c.WinDLL("ncrypt.dll", winmode=0x800)
    provider, key = c.c_void_p(), c.c_void_p()
    check(api.NCryptOpenStorageProvider(c.byref(provider), PROVIDER, 0), "open platform provider")
    try:
        flags = PlatformKey(api, provider).number("Impl Type")
        if not flags & HARDWARE:
            raise RuntimeError("hardware provider required")
        check(api.NCryptCreatePersistedKey(provider, c.byref(key), "ECDSA_P256", None, 0, 0),
              "create unnamed P-256 key")
        check(api.NCryptFinalizeKey(key, SILENT), "finalize")
        signer = PlatformKey(api, key)
        if signer.number("Export Policy") != 0:
            raise RuntimeError("unexpected key export policy")
        yield signer, dict(provider=PROVIDER, implementation_flags=flags, tpm_version=version,
                           export_policy=0, independent_attestation=False)
    finally:
        if key.value:
            api.NCryptFreeObject(key)
        api.NCryptFreeObject(provider)


def compact(data):
    return json.dumps(data, separators=(",", ":"), sort_keys=True).encode("utf-8")


def observe(nonce):
    if not re.fullmatch("[0-9a-f]{64}", nonce):
        raise ValueError("invalid challenge")
    source = Path(__file__).with_name("verify.py")
    with signing_key() as (signer, facts):
        public = signer.public_point().hex()
        before = sha256(source.read_bytes()).digest()
        plan = ["read.verifier", "compare.digest"]
        after = sha256(source.read_bytes()).digest()
        if before != after:
            raise RuntimeError("verifier changed while reading")
        run = secrets.token_hex(16)
        body = compact(dict(v=1, run=run, nonce=nonce, seq=0,
                            plan_hash=sha256(compact(plan)).hexdigest(), tool_invocations=plan,
                            pre_state_hash=before.hex(), post_state_hash=after.hex(),
                            policy_proof=sha256(compact(facts)).hexdigest(), status="observed",
                            rollback_pointer="none", previous="0"*64,
                            merkle_root=sha256(b"\0" + after).hexdigest()))
        envelope = dict(alg="ES256-TPM-PCP", public_key=public, body=body.hex(),
                        signature=signer.sign(body).hex())
    anchor = dict(v=1, run=run, count=1, nonce=nonce, public_key=public,
                  final_hash=sha256(body).hexdigest())
    return envelope, anchor, facts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="new local output directory")
    parser.add_argument("--nonce", required=True)
    args = parser.parse_args()
    row, pin, observed = observe(args.nonce)
    args.directory.mkdir(mode=0o700)
    for name, record in (("receipt.jsonl", row), ("anchor.json", pin), ("provider.json", observed)):
        (args.directory / name).write_bytes(compact(record) + b"\n")
    print(json.dumps(observed))
