# SPDX-License-Identifier: MIT
"""Signed synthetic fixtures only. No models, HTTP, user documents or app launch."""
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from . import check_research as checker
else:
    import check_research as checker


def encode(v):
    return json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()


def h(v):
    return sha256(v).hexdigest()


def chain(key, run, plan, policy, rows, error):
    pub = key.public_key().public_bytes_raw().hex()
    nonce = h(run.encode())
    previous = "0"*64
    leaves, raw = [], b""
    for i, (tool, state, before, after) in enumerate(rows):
        leaves.append(sha256(b"\0"+bytes.fromhex(after)).digest())
        level = leaves[:]
        while len(level) > 1:
            level = [sha256(b"\1"+level[k]+level[k+1]).digest() if k+1 < len(level)
                     else level[k] for k in range(0, len(level), 2)]
        body = dict(v=1, run=run, seq=i, nonce=nonce, plan_hash=plan, pre_state_hash=before,
                    post_state_hash=after, tool_invocations=[tool], policy_proof=h(policy),
                    rollback_pointer="none", previous=previous, merkle_root=level[0].hex(), status=state)
        if i == 2:
            changes = {"policy": ("policy_proof", h(b"other")), "merkle": ("merkle_root", h(b"other")),
                       "tool": ("tool_invocations", ["research.0.render", "other"]),
                       "flow": ("pre_state_hash", h(b"bad")), "signature_scope": ("run", "c"*32),
                       "rollback": ("rollback_pointer", "../outside"), "previous": ("previous", h(b"fork"))}
            if error in changes:
                k, value = changes[error]
                body[k] = value
        data = encode(body)
        signature = key.sign(b"SwarmOS/receipt/v1\0" + data)
        raw += encode(dict(alg=getattr(key,"fixture_algorithm","Ed25519-SW"), public_key=pub,
                           body=data.hex(), signature=signature.hex())) + b"\n"
        previous = h(data)
    return dict(v=1, run=run, nonce=nonce, public_key=pub, final_hash=previous, count=len(rows)), raw


def package(kind):
    out = BytesIO()
    with ZipFile(out, "w") as archive:
        archive.writestr("[Content_Types].xml", b"<Types/>")
        archive.writestr(kind, b"<synthetic/>")
    return out.getvalue()


def fixture(root, mode=None, *, key=None):
    root = Path(root)
    bundle, source = root/"bundle", root/"source"
    bundle.mkdir()
    source.mkdir()
    key = key or Ed25519PrivateKey.generate()
    query = "solar photovoltaic energy"
    runs = ["a"*32, "b"*32]
    requests = checker.requests(query, 3)
    plan = h(encode(["research/v1", runs[0], query, 3, requests]))
    provider_hash = h(b"synthetic index bytes")
    actions = [("research.Crossref.get", "prepared", plan, requests[0]),
               ("research.OpenAlex.get", "prepared", plan, requests[1]),
               ("research.Crossref.index", "observed", requests[0], provider_hash),
               ("research.OpenAlex.index", "failed", requests[1], h(b"index unavailable")),
               ("research.collection", "observed", plan, h(b"redacted collection"))]
    if mode == "source_swap":
        actions[2], actions[3] = actions[3], actions[2]
    src, ledger = chain(key, runs[0], plan,
                        b"scholar-index-v1/abstract-only/public-https/no-follow/no-credentials/no-model",
                        actions, None)
    rows, locators = [], []
    for n in [1, 2, 3]:
        doi = "10.1234/test"+str(n)
        row = dict(id=n, title=f"Solar energy {n}", authors="Fixture", year=2021,
                   venue="Example", doi=doi, url="https://doi.org/"+doi, provider="Crossref",
                   kind="abstract", excerpt=f"Solar energy report {n} for testing.")
        locator = f"/message/items/{n-1}"
        digest = h(encode(["research-source/v1", provider_hash, dict(row, locator=locator, digest="")]))
        locators.append(dict(id=n, provider="Crossref", doi=doi, kind="abstract", locator=locator, digest=digest))
        rows.append(dict(row, digest=digest))
    proof = dict(anchor=src, providers=[dict(name="Crossref", status="read", returned=3, hash=provider_hash),
                                       dict(name="OpenAlex", status="failed", returned=0, hash="")],
                 retrieved_utc_ms=1735689600000, topic=query, requested=3, abstracts=3, metadata_only=0,
                 complete=True, locators=locators, note="Synthetic fixture")
    (source/"locators.json").write_bytes(encode(proof))
    (source/"receipts.jsonl").write_bytes(ledger)
    brief = dict(topic=query, date="2025-01-01", requested=3, sources=[rows[0], rows[2]],
                 findings=[dict(title="Observation", text="Only a fixture.", citations=[1, 3])],
                 cautions=["Indexed excerpts only."])
    ids = [1, 3]
    if mode in ("all", "false_collection"):
        brief["sources"] = rows
        ids = [1, 2, 3]
        full_rows = []
        for row, loc in zip(rows, locators):
            full_rows.append({**{k:v for k,v in row.items() if k != "digest"},
                              "locator":loc["locator"], "digest":row["digest"]})
        digest = h(encode(["research-collection/v1", runs[0], query, 3, True, 3, 0,
                           1735689600000, proof["providers"], full_rows]))
        actions[-1] = (*actions[-1][:3], digest if mode == "all" else h(b"unrelated collection"))
        src, ledger = chain(key, runs[0], plan,
                            b"scholar-index-v1/abstract-only/public-https/no-follow/no-credentials/no-model",
                            actions, None)
        proof["anchor"] = src
        (source/"locators.json").write_bytes(encode(proof))
        (source/"receipts.jsonl").write_bytes(ledger)
    if mode == "unknown":
        brief["findings"][0]["citations"] = [2]
    if mode == "no_source":
        brief["sources"] = []
    if mode == "id":
        ids = [3, 1]
    if mode == "metadata":
        rows[0]["kind"] = "metadata"
    if mode == "locator_sub":
        rows[0]["excerpt"] = "Entirely different text."
    if mode == "swapped_hosts":
        rows[0]["url"] = "https://other.example/10.1234/test1"
    if mode == "wrong_date":
        brief["date"] = "2024-01-01"
    outputs = ["Study.pdf", "Briefing.pptx", "Evidence.xlsx"]
    content = [b"%PDF-1.7\nsynthetic\n%%EOF\n", package("ppt/presentation.xml"), package("xl/workbook.xml")]
    if mode == "office_swap":
        content[1], content[2] = content[2], content[1]
    if mode == "zip_path":
        content[1] = package("../ppt/presentation.xml")
    for name, data in zip(outputs, content):
        (bundle/name).write_bytes(data)
    manifest = [dict(name=name, hash=h(b), bytes=len(b)) for name, b in zip(outputs, content)]
    if mode == "path":
        manifest[0]["name"] = "../Study.pdf"
    if mode == "sneak":
        outputs[2] = "Evidence.xlsx:payload"
    if mode == "size":
        manifest[1]["bytes"] += 1
    if mode == "duplicate_slot":
        manifest[1] = manifest[0]
    manifest_raw = encode(manifest)
    (bundle/"files.json").write_bytes(manifest_raw)
    plan = encode(dict(v=1, run=runs[1], source_anchor=src, ids=ids, brief=brief, outputs=outputs))
    (bundle/"plan.json").write_bytes(plan)
    actions = [("research.approve", "prepared", src["final_hash"], h(plan))]
    previous = h(plan)
    for slot in [2, 0, 1]:
        target = h(content[slot])
        actions.extend([(f"research.{slot}.render", "observed", previous, target),
                        (f"research.{slot}.write", "prepared", target, target),
                        (f"research.{slot}.readback", "verified", target, target)])
        previous = target
    actions.append(("research.finish", "verified", previous, h(manifest_raw)))
    if mode == "renderer":
        actions[1] = ("research.0.render", *actions[1][1:])
    if mode == "wrong_initial":
        actions[0] = (actions[0][0], "prepared", h(b"other source"), h(plan))
    if mode == "interleaved":
        actions[3], actions[4] = actions[4], actions[3]
    if mode == "unverified":
        actions[3] = (actions[3][0], "observed", *actions[3][2:])
    if mode == "wrong_manifest":
        actions[-1] = (*actions[-1][:3], h(b"other inventory"))
    if mode == "signer":
        key = Ed25519PrivateKey.generate()
    anchor, ledger = chain(key, runs[1], h(plan), b"research.bundle.v1/offline/selected-evidence/three-local-files",
                           actions, mode)
    (bundle/"anchor.json").write_bytes(encode(anchor))
    (bundle/"receipts.jsonl").write_bytes(ledger)
    pin = root/"pin.json"
    pin.write_bytes(encode(dict(anchor=anchor, source_anchor=src, plan_hash=h(plan))))
    return bundle, pin, source


class ResearchVerifier(unittest.TestCase):
    def test_rebuild_complete_index_in_original_order(self):
        with TemporaryDirectory() as tmp:
            bundle, pin, source = fixture(tmp, "all")
            self.assertTrue(checker.verify(bundle, pin, source)["full_collection_reconstructed"])
            doc = json.loads((source/"locators.json").read_bytes())
            doc["providers"][0] = dict(reversed(list(doc["providers"][0].items())))
            (source/"locators.json").write_bytes(encode(doc))
            self.assertTrue(checker.verify(bundle, pin, source)["full_collection_reconstructed"])
            for key, change in (("time", lambda d: d.update(retrieved_utc_ms=1735689600001)),
                                ("count", lambda d: d["providers"][0].update(returned=4))):
                with self.subTest(key=key):
                    copy = json.loads(encode(doc))
                    change(copy)
                    (source/"locators.json").write_bytes(encode(copy))
                    with self.assertRaisesRegex(ValueError, "signed collection"):
                        checker.verify(bundle, pin, source)
        with TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "signed collection"):
                checker.verify(*fixture(tmp, "false_collection"))

    def test_public_commitments_cannot_stand_in_for_the_full_export(self):
        here = Path(__file__).parent / "research23"
        root = here / "commitments"
        source = here / "source-proof"
        pin = here / "pin.json"
        self.assertEqual(h(pin.read_bytes()), "3a14cbce4cd62c1df6614c2c8bd39165076ed3138e6f5c56767285284175077a")
        r = checker.verify(root, pin, source, commitments_only=True)
        self.assertEqual((r["receipts"], r["source_receipts"]), (11, 5))
        self.assertTrue(r["commitments_verified"] and r["source_chain_verified"])
        self.assertFalse(r["plan_checked"] or r["output_bytes_checked"] or r["complete"])
        self.assertEqual(r["selected_projections_checked"], 0)
        with self.assertRaises(checker.work.Rejected):
            checker.verify(root, pin, source)

    def test_only_bounded_coverage_workbook_in_presentation(self):
        path = "ppt/embeddings/Coverage.xlsx"

        def chart(content, member=path):
            data = BytesIO(package("ppt/presentation.xml"))
            with ZipFile(data, "a") as zip_file:
                zip_file.writestr(member, content)
            return data.getvalue()

        workbook = package("xl/workbook.xml")
        checker.renderer("Briefing.pptx", chart(workbook))
        for data in [chart(b"bad"), chart(chart(workbook)), chart(workbook, "ppt/embeddings/other.xlsx"),
                     chart(b"x"*262145), chart(package("ppt/presentation.xml"))]:
            with self.assertRaises(checker.work.Rejected):
                checker.renderer("Briefing.pptx", data)

    def test_verified_export_and_redacted_proof_have_different_claims(self):
        with TemporaryDirectory() as tmp:
            bundle, pin, source = fixture(tmp)
            result = checker.verify(bundle, pin)
            self.assertTrue(result["complete"])
            self.assertFalse(result["source_chain_verified"])
            self.assertEqual(result["receipts"], 11)
            linked = checker.verify(bundle, pin, source)
            self.assertTrue(linked["source_chain_verified"])
            self.assertEqual(linked["selected_projections_checked"], 2)
            self.assertFalse(linked["raw_provider_responses_checked"])
            self.assertFalse(linked["full_collection_reconstructed"])
            self.assertFalse(linked["answer_accuracy_checked"])
            self.assertEqual(linked["source_receipts"], 5)

    def test_signed_invalid_profile(self):
        for mode in ("source_swap", "wrong_date", "wrong_initial", "policy", "merkle", "signature_scope",
                     "flow", "previous", "rollback", "tool", "renderer", "interleaved", "unverified",
                     "wrong_manifest", "unknown", "no_source", "id", "swapped_hosts", "metadata",
                     "locator_sub", "path", "sneak", "size", "duplicate_slot", "signer",
                     "office_swap", "zip_path"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                with self.assertRaises(ValueError):
                    checker.verify(*fixture(tmp, mode))

    def test_tamper_after_signing(self):
        for mode in ("append", "missing", "extra", "rename", "duplicate", "order", "output",
                     "raw", "unchecked", "key", "challenge", "pin", "wrong_plan", "source",
                     "in_place", "aliases", "pointer", "wrong_doi", "provider", "source_hash",
                     "wrong_signature", "repeated", "redacted_duplicate"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                bundle, pin, source = fixture(tmp)
                ledger, plan = bundle/"receipts.jsonl", bundle/"plan.json"
                report, anchor = bundle/"Study.pdf", bundle/"anchor.json"
                data = json.loads(pin.read_bytes())
                src_file = source/"locators.json"
                doc = json.loads(src_file.read_bytes())
                if mode == "append":
                    report.write_bytes(report.read_bytes()+b"extra")
                if mode == "missing":
                    report.unlink()
                if mode == "extra":
                    (bundle/"unrecorded").mkdir()
                if mode == "rename":
                    report.rename(bundle/"other.pdf")
                if mode == "duplicate":
                    anchor.write_bytes(b'{"v":1,'+anchor.read_bytes()[1:])
                if mode == "order":
                    ledger.write_bytes(b"".join(reversed(ledger.read_bytes().splitlines(keepends=True))))
                if mode == "output":
                    (bundle/"Evidence.xlsx").write_bytes((bundle/"Briefing.pptx").read_bytes())
                if mode == "raw":
                    plan.write_bytes(plan.read_bytes()+b" ")
                if mode == "unchecked":
                    ledger.write_bytes(ledger.read_bytes().rstrip(b"\n"))
                if mode == "key":
                    data["anchor"]["public_key"] = h(b"other")
                if mode == "challenge":
                    data["source_anchor"]["nonce"] = h(b"other")
                if mode == "pin":
                    data["anchor"]["final_hash"] = h(b"other")
                if mode == "wrong_plan":
                    data["plan_hash"] = h(b"other")
                if mode == "source":
                    (source/"receipts.jsonl").write_bytes(ledger.read_bytes())
                if mode == "in_place":
                    pin = bundle/"pin.json"
                if mode == "aliases":
                    os.link(report, Path(tmp)/"alias.pdf")
                if mode == "pointer":
                    doc["locators"][0]["locator"] = "/results/0"
                if mode == "wrong_doi":
                    doc["locators"][0]["doi"] = "10.1234/substitute"
                if mode == "provider":
                    doc["providers"][1]["returned"] = 1
                if mode == "source_hash":
                    doc["providers"][0]["hash"] = h(b"other")
                if mode == "wrong_signature":
                    first, rest = ledger.read_bytes().split(b"\n", 1)
                    ledger.write_bytes(encode(dict(json.loads(first), signature="00"*64))+b"\n"+rest)
                if mode == "repeated":
                    doc["locators"][1]["locator"] = doc["locators"][0]["locator"]
                if mode == "redacted_duplicate":
                    doc["locators"][1]["doi"] = doc["locators"][0]["doi"]
                pin.write_bytes(encode(data))
                src_file.write_bytes(encode(doc))
                with self.assertRaises(ValueError):
                    checker.verify(bundle, pin, source)


if __name__ == "__main__":
    unittest.main()
