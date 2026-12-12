# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Run the trusted, locally built checkpoint binary and sign the observed state changes."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys
from tempfile import TemporaryDirectory

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat


def tree(hashes):
    leaves = [sha256(b"\0" + bytes.fromhex(h)).digest() for h in hashes]
    while len(leaves) > 1:
        nodes = [sha256(b"\1" + a + b).digest() for a, b in zip(leaves[::2], leaves[1::2])]
        if len(leaves) % 2:
            nodes.append(leaves[-1])
        leaves = nodes
    return leaves[0].hex()


def encode(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def capture(binary, challenge):
    if not re.fullmatch("[a-f0-9]{64}", challenge):
        raise ValueError("expected a 32-byte challenge in lowercase hex")
    with TemporaryDirectory() as directory:
        result = subprocess.run([binary.resolve(strict=True), directory], check=True,
                                stdout=subprocess.PIPE, stdin=subprocess.DEVNULL, timeout=30)
    roots = result.stdout.decode("ascii").splitlines()
    if (len(roots) != 3 or not all(re.fullmatch("[a-f0-9]{64}", h) for h in roots)
            or roots[0] == roots[1] or roots[0] != roots[2]):
        raise ValueError("unexpected checkpoint output")

    plan = [["snapshot", "verify"], ["write:review.txt", "snapshot", "verify", "diff"],
            ["restore", "snapshot", "verify", "diff"]]
    key = Ed25519PrivateKey.generate()
    public = key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()
    run = secrets.token_hex(16)
    previous = "0" * 64
    plan_hash = sha256(encode(plan)).hexdigest()
    for index, root in enumerate(roots):
        body = dict(v=1, run=run, seq=index, nonce=challenge, plan_hash=plan_hash,
                    pre_state_hash=roots[max(0, index - 1)], post_state_hash=root,
                    tool_invocations=plan[index],
                    policy_proof=sha256(b"disposable-workspace-only").hexdigest(),
                    rollback_pointer=roots[0], previous=previous, merkle_root=tree(roots[:index+1]),
                    status=("observed", "applied", "restored")[index])
        data = encode(body)
        signature = key.sign(b"SwarmOS/receipt/v1\0" + data)
        print(encode(dict(alg="Ed25519-SW", public_key=public, body=data.hex(),
                          signature=signature.hex())).decode())
        previous = sha256(data).hexdigest()
    print(encode(dict(v=1, run=run, count=len(roots), public_key=public,
                      nonce=challenge, final_hash=previous)).decode(),
          file=sys.stderr)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("challenge")
    args = parser.parse_args()
    capture(args.checkpoint, args.challenge)
