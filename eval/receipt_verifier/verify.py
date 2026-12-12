# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Verify a v1 JSONL receipt stream offline using three independent trust inputs."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import sqlite3
import sys

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import encode_dss_signature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
if __package__:
    from .audit import Audit
    from .conversation import Conversation, FIELDS as ROLE_FIELDS
else:
    from audit import Audit
    from conversation import Conversation, FIELDS as ROLE_FIELDS


DOMAIN = b"SwarmOS/receipt/v1\x00"
MAX_LINE = 2 * 1024 * 1024
MAX_BYTES = 64 * 1024 * 1024
MAX_RECORDS = 65536
FIELDS = frozenset("v run seq nonce plan_hash pre_state_hash post_state_hash "
                   "tool_invocations policy_proof rollback_pointer previous merkle_root status".split())


class Rejected(ValueError):
    """A checked input was inconsistent or exceeded a resource limit."""


def require(ok, reason):
    if not ok:
        raise Rejected(reason)


def binary(value, size=None):
    require(type(value) is str and len(value) % 2 == 0
            and (size is None or len(value) == 2 * size)
            and re.fullmatch("[0-9a-f]+", value), "invalid hex field")
    return bytes.fromhex(value)


def unique(pairs):
    obj = {}
    for name, value in pairs:
        require(name not in obj, "duplicate JSON member")
        obj[name] = value
    return obj


def parse(raw, fields):
    try:
        item = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    except (ValueError, RecursionError) as exc:
        raise Rejected("invalid JSON or duplicate member") from exc
    require(type(item) is dict and item.keys() == fields, "unexpected JSON fields")
    return item


def text(value):
    return (type(value) is str and 1 <= len(value) <= 256 and value.isascii()
            and value.isprintable() and bool(value.strip()))


def check_point(raw):
    # Decode the compressed Edwards y coordinate, ignoring the sign of x.
    # The last two values are the y coordinates of the order-eight points.
    y = int.from_bytes(raw, "little") & ((1 << 255) - 1)
    require(1 < y < 2**255 - 20 and y not in (
        int.from_bytes(bytes.fromhex("26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05"), "little"),
        int.from_bytes(bytes.fromhex("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a"), "little"),
    ), "small-order or noncanonical point")


def node(left, right):
    return sha256(b"\x01" + left + right).digest()


class Frontier:
    """Store one completed subtree per set bit of the number of leaves."""

    def __init__(self):
        self.trees = {}

    def add(self, post_state):
        current = sha256(b"\x00" + post_state).digest()
        height = 0
        while height in self.trees:
            current = node(self.trees.pop(height), current)
            height += 1
        self.trees[height] = current
        # Fold the small rightmost trees first. An unpaired node is promoted.
        for level in sorted(self.trees):
            if level > height:
                current = node(self.trees[level], current)
        return current


def signature_checker(algorithm, public_key):
    if algorithm == "Ed25519-SW":
        trusted = binary(public_key, 32)
        check_point(trusted)
        key = Ed25519PublicKey.from_public_bytes(trusted)

        def check_ed(signature, raw):
            check_point(signature[:32])
            key.verify(signature, DOMAIN + raw)
        return check_ed

    require(algorithm == "ES256-TPM-PCP", "unsupported algorithm")
    point = binary(public_key, 65)
    require(point[0] == 4, "uncompressed point required")
    try:
        key = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), point)
    except ValueError as exc:
        raise Rejected("invalid P-256 key") from exc

    def check_p256(signature, raw):
        r = int.from_bytes(signature[:32], "big")
        s = int.from_bytes(signature[32:], "big")
        key.verify(encode_dss_signature(r, s), DOMAIN + raw, ec.ECDSA(hashes.SHA256()))
    return check_p256


def verify(stream, *, public_key, nonce, final_hash, run, count, v, audit_plan=None,
           algorithm="Ed25519-SW", conversation=None, plan_sha256=None, policy_sha256=None,
           work_plan=None, gallery=None, candidates_sha256=None, gallery_retries=False,
           interrupted_gallery=False):
    require(type(v) is int and v == 1, "invalid anchor version")
    require(type(count) is int and 0 < count <= MAX_RECORDS, "invalid anchor count")
    require(text(run) and re.fullmatch("[A-Za-z0-9_-]{1,96}", run), "invalid run identifier")
    expected = count
    check = signature_checker(algorithm, public_key)
    binary(nonce, 32)
    binary(final_hash, 32)
    for pin in (plan_sha256, policy_sha256):
        if pin is not None:
            binary(pin, 32)
    previous = "0" * 64
    scope = None
    require(sum(x is not None for x in (audit_plan, conversation, work_plan, gallery)) <= 1,
            "conflicting receipt profiles")
    require(gallery is not None or candidates_sha256 is None, "candidate pin requires gallery")
    require(type(gallery_retries) is bool and (not gallery_retries or gallery is not None),
            "gallery retries require a gallery")
    require(type(interrupted_gallery) is bool and (not interrupted_gallery or gallery is not None),
            "interruption audit requires a gallery")
    if gallery is not None:
        if __package__:
            from .gallery import Gallery
        else:
            from gallery import Gallery
        scope = Gallery(Path(gallery), plan_sha256, candidates_sha256, require, binary, unique,
                        retries=gallery_retries, interrupted=interrupted_gallery)
        minimum = 2 + 3 * scope.count
        maximum = minimum + (6 * scope.count if gallery_retries else 0)
        require((2 if interrupted_gallery else minimum) <= expected <= maximum,
                "unexpected gallery receipt count")
        require(policy_sha256 is None or policy_sha256 == scope.policy, "wrong gallery policy")
        policy_sha256 = scope.policy
    if work_plan is not None:
        if __package__:
            from .work_plan import FIELDS as WORK_FIELDS, grant_digest
        else:
            from work_plan import FIELDS as WORK_FIELDS, grant_digest
        require(isinstance(work_plan, bytes) and len(work_plan) <= MAX_LINE, "invalid work plan input")
        document = parse(work_plan, WORK_FIELDS)
        work_digest = sha256(work_plan).hexdigest()
        grant = grant_digest(document, run, require)
        require(plan_sha256 is None or plan_sha256 == work_digest, "work plan conflicts with review")
        require(policy_sha256 is None or policy_sha256 == grant, "work grant conflicts with review")
        plan_sha256, policy_sha256 = work_digest, grant
    if conversation is not None:
        require(len(conversation) <= 4096, "conversation profile too large")
        scope = Conversation(parse(conversation, ROLE_FIELDS), require, binary)
    if audit_plan is not None:
        require(len(audit_plan) <= MAX_LINE, "audit plan too large")
        fields = {"goal_hash", "grant", "nodes", "revision", "run", "v"}
        scope = Audit(audit_plan, parse(audit_plan, fields), run, require)
    roots = Frontier()
    count = total = 0
    while True:
        line = stream.readline(MAX_LINE + 1)
        if not line:
            break
        total += len(line)
        require(len(line) <= MAX_LINE and total <= MAX_BYTES and count < expected,
                "receipt stream exceeds limits")
        envelope = parse(line, {"alg", "public_key", "signature", "body"})
        require(envelope["alg"] == algorithm, "unexpected signing algorithm")
        require(envelope["public_key"] == public_key, "untrusted signer")
        require(type(envelope["body"]) is str and len(envelope["body"]) <= 32768,
                "body exceeds limit")
        raw = binary(envelope["body"])
        signature = binary(envelope["signature"], 64)
        try:
            check(signature, raw)
        except InvalidSignature as exc:
            raise Rejected("signature mismatch") from exc

        body = parse(raw, FIELDS)
        require(type(body["v"]) is int and body["v"] == 1, "unexpected version")
        require(type(body["seq"]) is int and body["seq"] == count, "sequence mismatch")
        require(body["nonce"] == nonce, "wrong challenge")
        require(body["previous"] == previous, "broken chain")
        for name in ("plan_hash", "pre_state_hash", "post_state_hash", "policy_proof"):
            binary(body[name], 32)
        if plan_sha256 is not None:
            require(body["plan_hash"] == plan_sha256, "reviewed plan digest mismatch")
        if policy_sha256 is not None:
            require(body["policy_proof"] == policy_sha256, "reviewed policy digest mismatch")
        require(body["run"] == run, "wrong run")
        require(text(body["rollback_pointer"]), "invalid rollback pointer")
        require(body["status"] in ("observed", "prepared", "applied", "verified", "restored",
                                   "blocked", "failed"), "invalid status")
        tools = body["tool_invocations"]
        require(type(tools) is list and 1 <= len(tools) <= 8 and all(text(t) for t in tools),
                "invalid tools")
        if count == 0:
            plan, first = body["plan_hash"], body["pre_state_hash"]
        else:
            require(body["plan_hash"] == plan, "plan changed")
            if not scope:
                require(body["pre_state_hash"] == last, "state discontinuity")
        if scope:
            scope.observe(body)
        last = body["post_state_hash"]
        root = roots.add(bytes.fromhex(last)).hex()
        require(body["merkle_root"] == root, "incorrect Merkle root")
        previous = sha256(raw).hexdigest()
        count += 1

    require(count == expected, "incomplete receipt stream")
    require(previous == final_hash, "final digest mismatch")
    return dict(verified=not interrupted_gallery, algorithm=algorithm, hardware_attested=False,
                **({"chain_verified": True} if interrupted_gallery else {}),
                run=run, records=count, plan_hash=plan, final_hash=previous,
                merkle_root=root, initial_state=first, final_state=last, last_status=body["status"],
                **(scope.result() if scope else {}),
                **({"work_plan_checked": True, "work_grant_sha256": grant,
                    "work_nodes": len(document["nodes"])} if work_plan is not None else {}))


def consume(path, nonce, digest):
    """Commit the challenge once, after full verification and before reporting success."""
    db = sqlite3.connect(path, timeout=5)
    try:
        db.execute("PRAGMA synchronous=FULL")
        with db:
            db.execute("CREATE TABLE IF NOT EXISTS consumed "
                       "(nonce TEXT PRIMARY KEY, digest TEXT NOT NULL)")
            db.execute("INSERT INTO consumed VALUES (?, ?)", (nonce, digest))
    except sqlite3.IntegrityError as exc:
        raise Rejected("challenge already consumed") from exc
    finally:
        db.close()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    parser.add_argument("--anchor", type=Path, required=True, help="separately trusted anchor file")
    parser.add_argument("--nonce", required=True, help="challenge issued before the run")
    parser.add_argument("--plan-sha256", help="trusted SHA-256 of the exact reviewed plan bytes")
    parser.add_argument("--policy-sha256", help="trusted policy proof digest required on every receipt")
    parser.add_argument("--candidates-sha256", help="independent candidate manifest digest for a gallery")
    parser.add_argument("--gallery-retries", action="store_true",
                        help="allow at most two signed retries per slot of a completed gallery")
    parser.add_argument("--consume-in", type=Path, help="trusted local SQLite file for one-time acceptance")
    profile = parser.add_mutually_exclusive_group()
    profile.add_argument("--gallery", type=Path, help="successful Commons gallery with no retries")
    profile.add_argument("--work-plan", type=Path, help="reviewed desktop v1 plan with a constant grant proof")
    profile.add_argument("--audit-plan", type=Path, help="exact workspace audit plan for file-scoped readbacks")
    profile.add_argument("--conversation", type=Path, help="trusted desktop turn or notes commitments")
    parser.add_argument("--algorithm", choices=["Ed25519-SW", "ES256-TPM-PCP"], default="Ed25519-SW",
                        help="pin the expected algorithm independently of the envelope")
    args = parser.parse_args(argv)
    try:
        with args.anchor.open("rb") as source:
            raw = source.read(4097)
        require(len(raw) <= 4096, "anchor exceeds limit")
        pin = parse(raw, {"public_key", "nonce", "run", "v", "count", "final_hash"})
        require(pin["nonce"] == args.nonce, "anchor challenge mismatch")
        plan = None
        if args.audit_plan or args.work_plan:
            with (args.audit_plan or args.work_plan).open("rb") as source:
                plan = source.read(MAX_LINE + 1)
        conversation = None
        if args.conversation:
            with args.conversation.open("rb") as source:
                conversation = source.read(4097)
        with args.file.open("rb") as stream:
            report = verify(stream, audit_plan=plan if args.audit_plan else None,
                            work_plan=plan if args.work_plan else None, algorithm=args.algorithm,
                            conversation=conversation, plan_sha256=args.plan_sha256,
                            policy_sha256=args.policy_sha256, gallery=args.gallery,
                            candidates_sha256=args.candidates_sha256, gallery_retries=args.gallery_retries, **pin)
        if args.plan_sha256 is not None:
            report["reviewed_plan_sha256"] = args.plan_sha256
        if args.policy_sha256 is not None:
            report["reviewed_policy_sha256"] = args.policy_sha256
        if args.consume_in:
            consume(args.consume_in.resolve(), args.nonce, report["final_hash"])
        report["consumed"] = bool(args.consume_in)
    except (OSError, sqlite3.Error, Rejected) as exc:
        reason = str(exc) if isinstance(exc, Rejected) else "unable to access proof or ledger"
        print(json.dumps(dict(verified=False, reason=reason)), file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
